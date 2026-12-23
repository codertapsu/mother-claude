//! Leases: which session (a Claude Code session, a ChatGPT conversation)
//! acts in which browser tabs.
//!
//! One lease per calling session *and browser*, opened on the session's
//! first browser tool call there (`lease.open`: the extension makes a tab
//! group titled after the session, and another in each window the session
//! works in — private windows too). A session may hold leases in several
//! browsers at once (Chrome and Edge, say). Its *current* lease — the one it
//! last opened, opened or selected a tab in, or was connected to from a
//! side panel — is where a command without a `tabId` goes.
//!
//! A lease stays however long the session goes without a command — idle,
//! busy elsewhere, or ended (a session continued later keeps its tabs) —
//! until the user disconnects it, closes the browser (the next `hello` says
//! `freshBrowser`) or quits the app. Disconnecting is Stop or closing its
//! last group (`lease.revoked`; then the session's commands are refused for
//! [`STOP_MS`] in every browser unless the user resumes it, and every other
//! session acting in those browsers within the same minute needs an
//! approval), or removing the browser.
//!
//! Tab ids: every browser numbers its own tabs, so Chrome and Edge can both
//! have a tab 7. Sessions see one number per tab ([`Leases::handle`]): the
//! browser's own id while no other browser's tab holds that number, else a
//! fresh one — so with one browser nothing changes. The table lasts while
//! the browser runs (it goes when the browser restarts or is removed).
//!
//! Also here: what the desktop knows about each lease tab
//! ([`super::page::TabInfo`], by lease and the browser's own tab id) and the
//! per-minute action counters.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use serde::Serialize;

use super::page::{TabInfo, ACTIVE};

/// How long a Stop refuses the stopped session's commands.
pub const STOP_MS: i64 = 60 * 1000;
/// Window of the per-minute action counter.
const BURST_WINDOW_MS: i64 = 60 * 1000;
/// Where the tab ids a browser's own number can't be start.
const FRESH_HANDLES: i64 = 100_000;

/// Chrome's tab group colours, in the order leases take them.
pub const COLORS: [&str; 9] = [
    "blue", "green", "purple", "orange", "cyan", "pink", "yellow", "red", "grey",
];

/// One session's right to act in one browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub id: String,
    pub session: String,
    pub title: String,
    pub browser: String,
    pub color: String,
    /// The group `lease.opened` named (a lease spanning windows has one
    /// group in each; the extension keeps those).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<i64>,
    pub opened_at: i64,
    pub last_used: i64,
    /// The browser's own id of the tab commands without one go to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_tab: Option<i64>,
}

/// A session the user stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stop {
    pub session: String,
    /// Where it was pressed (from the desktop: the session's current lease's
    /// browser). A Stop holds the session in every browser.
    pub browser: String,
    pub at: i64,
    pub until: i64,
    /// `user` (the side panel) or `desktop` (this app).
    pub by: String,
    /// The lease it closed in that browser, if the session had one there
    /// (the side panel's `lease.resumed` names it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease: Option<String>,
}

/// One of a session's tabs, as the session and the dashboard see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTab {
    /// The id the session uses ([`Leases::handle`]).
    pub id: i64,
    pub browser: String,
    pub lease: String,
    /// Commands without a `tabId` go here.
    pub active: bool,
    pub info: TabInfo,
}

#[derive(Debug, Default)]
struct Inner {
    /// Lease id → lease (at most one per session and browser).
    leases: HashMap<String, Lease>,
    /// Session → the lease its commands without a tab go to.
    current: HashMap<String, String>,
    /// Lease id → the browser's own tab id → what is known.
    tabs: HashMap<String, HashMap<i64, TabInfo>>,
    /// (browser, its own tab id) → the id sessions see, and back.
    handles: HashMap<(String, i64), i64>,
    natives: HashMap<i64, (String, i64)>,
    next_handle: i64,
    stops: HashMap<String, Stop>,
    /// Browser → when its last Stop happened.
    browser_stops: HashMap<String, i64>,
    /// Sessions the user resumed after a Stop (exempt from the after-Stop
    /// approvals of that minute).
    resumed: HashSet<String>,
    /// (session, origin) → when its counted actions happened.
    burst: HashMap<(String, String), VecDeque<i64>>,
    next_color: usize,
}

impl Inner {
    /// The session's current lease: the one it chose last, else the one it
    /// used last.
    fn current_of(&self, session: &str) -> Option<&Lease> {
        if let Some(l) = self.current.get(session).and_then(|id| self.leases.get(id)) {
            return Some(l);
        }
        self.leases
            .values()
            .filter(|l| l.session == session)
            .max_by(|a, b| {
                (a.last_used, a.opened_at, &a.id).cmp(&(b.last_used, b.opened_at, &b.id))
            })
    }

    fn lease_in(&self, session: &str, browser: &str) -> Option<&Lease> {
        self.leases
            .values()
            .find(|l| l.session == session && l.browser == browser)
    }

    fn drop_lease(&mut self, id: &str) -> Option<Lease> {
        let lease = self.leases.remove(id)?;
        self.tabs.remove(id);
        if self.current.get(&lease.session).map(String::as_str) == Some(id) {
            self.current.remove(&lease.session);
        }
        Some(lease)
    }

    fn handle_of(&mut self, browser: &str, native: i64) -> i64 {
        if native < 0 {
            return native;
        }
        let key = (browser.to_string(), native);
        if let Some(h) = self.handles.get(&key) {
            return *h;
        }
        let h = if self.natives.contains_key(&native) {
            self.next_handle = self.next_handle.max(FRESH_HANDLES);
            while self.natives.contains_key(&self.next_handle) {
                self.next_handle += 1;
            }
            self.next_handle += 1;
            self.next_handle - 1
        } else {
            native
        };
        self.handles.insert(key.clone(), h);
        self.natives.insert(h, key);
        h
    }
}

/// The lease table.
#[derive(Debug, Default)]
pub struct Leases {
    inner: Mutex<Inner>,
}

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

impl Leases {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The session's current lease (see the module docs).
    pub fn get(&self, session: &str) -> Option<Lease> {
        self.lock().current_of(session).cloned()
    }

    /// The session's lease in one browser.
    pub fn get_in(&self, session: &str, browser: &str) -> Option<Lease> {
        self.lock().lease_in(session, browser).cloned()
    }

    /// Every lease of a session, the current one first, then the most
    /// recently used.
    pub fn of_session(&self, session: &str) -> Vec<Lease> {
        let g = self.lock();
        let current = g.current_of(session).map(|l| l.id.clone());
        let mut out: Vec<Lease> = g
            .leases
            .values()
            .filter(|l| l.session == session)
            .cloned()
            .collect();
        out.sort_by_key(|l| {
            (
                Some(&l.id) != current.as_ref(),
                std::cmp::Reverse(l.last_used),
                l.opened_at,
            )
        });
        out
    }

    /// The lease with this id.
    pub fn by_id(&self, lease: &str) -> Option<Lease> {
        self.lock().leases.get(lease).cloned()
    }

    pub fn all(&self) -> Vec<Lease> {
        let mut out: Vec<Lease> = self.lock().leases.values().cloned().collect();
        out.sort_by_key(|l| (std::cmp::Reverse(l.last_used), l.opened_at));
        out
    }

    /// The leases in one browser.
    pub fn in_browser(&self, browser: &str) -> Vec<Lease> {
        let mut out: Vec<Lease> = self
            .lock()
            .leases
            .values()
            .filter(|l| l.browser == browser)
            .cloned()
            .collect();
        out.sort_by_key(|l| l.opened_at);
        out
    }

    /// A colour no other lease of `browser` shows, if there is one.
    pub fn pick_color(&self, browser: &str) -> &'static str {
        let mut g = self.lock();
        let used: HashSet<String> = g
            .leases
            .values()
            .filter(|l| l.browser == browser)
            .map(|l| l.color.clone())
            .collect();
        for i in 0..COLORS.len() {
            let c = COLORS[(g.next_color + i) % COLORS.len()];
            if !used.contains(c) {
                g.next_color = (g.next_color + i + 1) % COLORS.len();
                return c;
            }
        }
        let c = COLORS[g.next_color % COLORS.len()];
        g.next_color = (g.next_color + 1) % COLORS.len();
        c
    }

    /// A new lease: it replaces the session's lease in that browser (and its
    /// tabs) and becomes the session's current one.
    pub fn insert(&self, lease: Lease) {
        let mut g = self.lock();
        let old: Vec<String> = g
            .leases
            .values()
            .filter(|l| l.session == lease.session && l.browser == lease.browser)
            .map(|l| l.id.clone())
            .collect();
        for id in old {
            g.drop_lease(&id);
        }
        g.tabs.remove(&lease.id);
        g.current.insert(lease.session.clone(), lease.id.clone());
        g.leases.insert(lease.id.clone(), lease);
    }

    /// Commands without a tab go to this lease now.
    pub fn make_current(&self, lease: &str) {
        let mut g = self.lock();
        if let Some(session) = g.leases.get(lease).map(|l| l.session.clone()) {
            g.current.insert(session, lease.to_string());
        }
    }

    /// Forget every lease of a session (and their tabs). Returns them.
    pub fn remove(&self, session: &str) -> Vec<Lease> {
        let mut g = self.lock();
        let ids: Vec<String> = g
            .leases
            .values()
            .filter(|l| l.session == session)
            .map(|l| l.id.clone())
            .collect();
        let mut out: Vec<Lease> = ids.iter().filter_map(|id| g.drop_lease(id)).collect();
        g.current.remove(session);
        out.sort_by_key(|l| std::cmp::Reverse(l.last_used));
        out
    }

    /// Forget one lease (and its tabs). Returns it.
    pub fn remove_lease(&self, lease: &str) -> Option<Lease> {
        self.lock().drop_lease(lease)
    }

    /// Forget every lease of a browser, and its tab ids. Returns them.
    pub fn remove_browser(&self, browser: &str) -> Vec<Lease> {
        let mut g = self.lock();
        let ids: Vec<String> = g
            .leases
            .values()
            .filter(|l| l.browser == browser)
            .map(|l| l.id.clone())
            .collect();
        let out = ids.iter().filter_map(|id| g.drop_lease(id)).collect();
        g.handles.retain(|(b, _), _| b != browser);
        g.natives.retain(|_, (b, _)| b != browser);
        out
    }

    /// A command ran in this lease (the Browser page shows when; nothing
    /// closes a lease for going without one).
    pub fn touch(&self, lease: &str) {
        if let Some(l) = self.lock().leases.get_mut(lease) {
            l.last_used = now_ms();
        }
    }

    // ── tab ids ──

    /// The id sessions see for a browser's tab (see the module docs).
    pub fn handle(&self, browser: &str, native: i64) -> i64 {
        self.lock().handle_of(browser, native)
    }

    /// The browser and its own tab id behind an id a session used, if the
    /// desktop gave it out.
    pub fn resolve(&self, handle: i64) -> Option<(String, i64)> {
        self.lock().natives.get(&handle).cloned()
    }

    // ── tabs ──

    /// The key of a tab in a lease: the one named (the browser's own id),
    /// else the lease's active tab.
    pub fn tab_key(&self, lease: &str, tab: Option<i64>) -> i64 {
        tab.or_else(|| self.lock().leases.get(lease).and_then(|l| l.active_tab))
            .unwrap_or(ACTIVE)
    }

    /// A copy of what is known about a tab.
    pub fn tab(&self, lease: &str, key: i64) -> Option<TabInfo> {
        self.lock()
            .tabs
            .get(lease)
            .and_then(|t| t.get(&key))
            .cloned()
    }

    /// What is known about one of a session's tabs, by the id it sees.
    pub fn session_tab(&self, session: &str, handle: i64) -> Option<TabInfo> {
        let g = self.lock();
        let (browser, native) = g.natives.get(&handle)?;
        let lease = g.lease_in(session, browser)?;
        g.tabs.get(&lease.id)?.get(native).cloned()
    }

    /// Change what is known about a tab.
    pub fn with_tab<R>(&self, lease: &str, key: i64, f: impl FnOnce(&mut TabInfo) -> R) -> R {
        let mut g = self.lock();
        let tabs = g.tabs.entry(lease.to_string()).or_default();
        f(tabs.entry(key).or_default())
    }

    /// The lease's active tab is `tab` now; what was learned while its id was
    /// unknown moves to it.
    pub fn set_active(&self, lease: &str, tab: i64) {
        let mut g = self.lock();
        let Some(l) = g.leases.get_mut(lease) else {
            return;
        };
        l.active_tab = Some(tab);
        let tabs = g.tabs.entry(lease.to_string()).or_default();
        if let Some(unknown) = tabs.remove(&ACTIVE) {
            tabs.entry(tab).or_insert(unknown);
        }
    }

    /// The lease's active tab is not known any more (the user's own tab
    /// joined it, and the extension made that one active).
    pub fn forget_active(&self, lease: &str) {
        if let Some(l) = self.lock().leases.get_mut(lease) {
            l.active_tab = None;
        }
    }

    /// A tab closed: forget it.
    pub fn close_tab(&self, lease: &str, tab: i64) {
        let mut g = self.lock();
        if let Some(tabs) = g.tabs.get_mut(lease) {
            tabs.remove(&tab);
        }
        if let Some(l) = g.leases.get_mut(lease) {
            if l.active_tab == Some(tab) {
                l.active_tab = None;
            }
        }
    }

    /// The tabs of a lease the desktop knows a page of, by the browser's own
    /// tab id (one whose id is not known yet stands as the active tab).
    pub fn tabs_of(&self, lease: &str) -> Vec<(i64, TabInfo)> {
        let g = self.lock();
        let active = g.leases.get(lease).and_then(|l| l.active_tab);
        let mut out: Vec<(i64, TabInfo)> = g
            .tabs
            .get(lease)
            .into_iter()
            .flatten()
            .filter(|(_, t)| t.url.is_some())
            .map(|(id, t)| {
                (
                    if *id == ACTIVE {
                        active.unwrap_or(ACTIVE)
                    } else {
                        *id
                    },
                    t.clone(),
                )
            })
            .collect();
        out.sort_by_key(|(id, _)| *id);
        out.dedup_by_key(|(id, _)| *id);
        out
    }

    /// Every tab of a session the desktop knows a page of, in every browser:
    /// the current lease's first, by the ids the session sees.
    pub fn session_tabs(&self, session: &str) -> Vec<SessionTab> {
        let leases = self.of_session(session);
        let current = leases.first().map(|l| l.id.clone());
        let mut out = Vec::new();
        for lease in &leases {
            for (native, info) in self.tabs_of(&lease.id) {
                let active = Some(&lease.id) == current.as_ref()
                    && lease.active_tab.is_some_and(|a| a == native);
                out.push(SessionTab {
                    id: self.handle(&lease.browser, native),
                    browser: lease.browser.clone(),
                    lease: lease.id.clone(),
                    active,
                    info,
                });
            }
        }
        out
    }

    /// The lease that has this tab (events name a tab, maybe a lease).
    pub fn lease_of_tab(&self, browser: &str, lease: Option<&str>, tab: i64) -> Option<Lease> {
        let g = self.lock();
        if let Some(id) = lease {
            return g.leases.get(id).filter(|l| l.browser == browser).cloned();
        }
        g.leases
            .values()
            .filter(|l| l.browser == browser)
            .find(|l| {
                l.active_tab == Some(tab) || g.tabs.get(&l.id).is_some_and(|t| t.contains_key(&tab))
            })
            .cloned()
    }

    // ── Stop ──

    /// The user stopped this session (in `browser`, closing `lease`, if
    /// any). It holds in every browser; [`Leases::note_stop_in`] marks the
    /// others it acted in.
    pub fn stop(&self, session: &str, browser: &str, lease: Option<&str>, by: &str) -> Stop {
        let now = now_ms();
        let stop = Stop {
            session: session.to_string(),
            browser: browser.to_string(),
            at: now,
            until: now + STOP_MS,
            by: by.to_string(),
            lease: lease.map(str::to_string),
        };
        let mut g = self.lock();
        g.stops.insert(session.to_string(), stop.clone());
        g.browser_stops.insert(browser.to_string(), now);
        g.resumed.remove(session);
        stop
    }

    /// A stopped session also acted in `browser`: the sessions acting there
    /// in the next minute need an approval too.
    pub fn note_stop_in(&self, browser: &str) {
        self.lock()
            .browser_stops
            .insert(browser.to_string(), now_ms());
    }

    /// The session's Stop while it still refuses commands.
    pub fn stopped(&self, session: &str) -> Option<Stop> {
        let now = now_ms();
        self.lock()
            .stops
            .get(session)
            .filter(|s| now < s.until)
            .cloned()
    }

    /// Every Stop still in force.
    pub fn stops(&self) -> Vec<Stop> {
        let now = now_ms();
        let mut out: Vec<Stop> = self
            .lock()
            .stops
            .values()
            .filter(|s| now < s.until)
            .cloned()
            .collect();
        out.sort_by_key(|s| s.at);
        out
    }

    /// The user resumed a stopped session. `false` when it was not stopped.
    pub fn resume(&self, session: &str) -> bool {
        let mut g = self.lock();
        let was = g.stops.remove(session).is_some();
        if was {
            g.resumed.insert(session.to_string());
        }
        was
    }

    /// Resume the session whose live Stop in `browser` closed `lease` (the
    /// side panel's Resume): that session, or `None` when no such Stop holds.
    pub fn resume_lease(&self, browser: &str, lease: &str) -> Option<String> {
        let now = now_ms();
        let session = self
            .lock()
            .stops
            .values()
            .find(|s| s.browser == browser && s.lease.as_deref() == Some(lease) && now < s.until)
            .map(|s| s.session.clone())?;
        self.resume(&session).then_some(session)
    }

    /// Another session was stopped in `browser` less than a minute ago (and
    /// this one was not resumed since).
    pub fn after_stop(&self, browser: &str, session: &str) -> bool {
        let now = now_ms();
        let g = self.lock();
        g.browser_stops
            .get(browser)
            .is_some_and(|at| now - at < STOP_MS)
            && !g.resumed.contains(session)
            && !g.stops.get(session).is_some_and(|s| now < s.until)
    }

    // ── per-minute counters ──

    /// This session's counted actions on `origin` in the last minute.
    pub fn recent_actions(&self, session: &str, origin: &str) -> usize {
        let now = now_ms();
        let mut g = self.lock();
        let key = (session.to_string(), origin.to_string());
        let Some(q) = g.burst.get_mut(&key) else {
            return 0;
        };
        while q.front().is_some_and(|t| now - t >= BURST_WINDOW_MS) {
            q.pop_front();
        }
        q.len()
    }

    /// Count one action.
    pub fn count_action(&self, session: &str, origin: &str) {
        let mut g = self.lock();
        let q = g
            .burst
            .entry((session.to_string(), origin.to_string()))
            .or_default();
        q.push_back(now_ms());
        while q.len() > 1000 {
            q.pop_front();
        }
    }

    /// An approved burst starts a fresh minute.
    pub fn reset_actions(&self, session: &str, origin: &str) {
        self.lock()
            .burst
            .remove(&(session.to_string(), origin.to_string()));
    }

    /// Drop expired Stops and empty counters.
    pub fn sweep(&self) {
        let now = now_ms();
        let mut g = self.lock();
        g.stops.retain(|_, s| now < s.until);
        g.browser_stops.retain(|_, at| now - *at < STOP_MS);
        // A resume matters only during the minute after a Stop.
        if g.browser_stops.is_empty() {
            g.resumed.clear();
        }
        g.burst
            .retain(|_, q| q.back().is_some_and(|t| now - t < BURST_WINDOW_MS));
    }

    /// Pretend a Stop happened `ago_ms` earlier (tests).
    #[doc(hidden)]
    pub fn age_stops_for_test(&self, ago_ms: i64) {
        let mut g = self.lock();
        for s in g.stops.values_mut() {
            s.at -= ago_ms;
            s.until -= ago_ms;
        }
        for at in g.browser_stops.values_mut() {
            *at -= ago_ms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lease(session: &str, browser: &str, color: &str) -> Lease {
        Lease {
            id: format!("l_{session}_{browser}"),
            session: session.into(),
            title: "t".into(),
            browser: browser.into(),
            color: color.into(),
            group_id: None,
            opened_at: now_ms(),
            last_used: now_ms(),
            active_tab: None,
        }
    }

    #[test]
    fn leases_colors_and_tabs() {
        let l = Leases::default();
        let c1 = l.pick_color("b1");
        l.insert(lease("s1", "b1", c1));
        let c2 = l.pick_color("b1");
        assert_ne!(c1, c2, "a free colour");
        l.insert(lease("s2", "b1", c2));
        assert_eq!(l.in_browser("b1").len(), 2);
        assert_eq!(l.by_id("l_s2_b1").unwrap().session, "s2");

        // Learned while the active tab was unknown, then moved to it.
        let key = l.tab_key("l_s1_b1", None);
        assert_eq!(key, ACTIVE);
        l.with_tab("l_s1_b1", key, |t| {
            t.navigated(Some("https://x.test/".into()), None)
        });
        l.set_active("l_s1_b1", 42);
        assert_eq!(l.tab_key("l_s1_b1", None), 42);
        assert_eq!(
            l.tab("l_s1_b1", 42).unwrap().url.as_deref(),
            Some("https://x.test/")
        );
        assert_eq!(
            l.lease_of_tab("b1", None, 42).map(|l| l.session).as_deref(),
            Some("s1")
        );
        assert_eq!(
            l.lease_of_tab("b1", Some("l_s2_b1"), 7)
                .map(|l| l.session)
                .as_deref(),
            Some("s2")
        );
        assert_eq!(l.lease_of_tab("b2", Some("l_s2_b1"), 7), None);
        l.close_tab("l_s1_b1", 42);
        assert!(l.tab("l_s1_b1", 42).is_none());
        assert_eq!(l.get("s1").unwrap().active_tab, None);

        assert_eq!(l.remove_browser("b1").len(), 2);
        assert!(l.all().is_empty());
    }

    /// A session works in two browsers at once: each has its lease and its
    /// tabs, the one it chose last is current, and removing one browser
    /// leaves the other.
    #[test]
    fn a_session_holds_a_lease_in_each_browser() {
        let l = Leases::default();
        l.insert(lease("s1", "chrome", "blue"));
        l.insert(lease("s1", "edge", "blue"));
        assert_eq!(l.of_session("s1").len(), 2);
        assert_eq!(
            l.get("s1").unwrap().browser,
            "edge",
            "the newest is current"
        );
        l.make_current("l_s1_chrome");
        assert_eq!(l.get("s1").unwrap().browser, "chrome");
        assert_eq!(l.of_session("s1")[0].browser, "chrome", "current first");
        assert_eq!(l.get_in("s1", "edge").unwrap().id, "l_s1_edge");

        // A new lease in a browser replaces the old one there, tabs and all.
        l.with_tab("l_s1_edge", 3, |t| {
            t.navigated(Some("https://e.test/".into()), None)
        });
        let mut again = lease("s1", "edge", "red");
        again.id = "l_s1_edge_2".into();
        l.insert(again);
        assert_eq!(l.of_session("s1").len(), 2);
        assert!(l.by_id("l_s1_edge").is_none());
        assert!(l.tab("l_s1_edge", 3).is_none());
        assert_eq!(l.get("s1").unwrap().id, "l_s1_edge_2");

        // One lease goes: the other is current.
        l.remove_lease("l_s1_edge_2");
        assert_eq!(l.get("s1").unwrap().browser, "chrome");
        assert_eq!(l.remove("s1").len(), 1);
        assert!(l.get("s1").is_none());
    }

    /// Two browsers both have a tab 7: the first keeps its number, the
    /// second gets a fresh one, and each resolves back to its own browser.
    #[test]
    fn tab_ids_stay_apart_across_browsers() {
        let l = Leases::default();
        assert_eq!(l.handle("chrome", 7), 7, "a browser's own id while free");
        assert_eq!(l.handle("chrome", 7), 7, "stable");
        let edge7 = l.handle("edge", 7);
        assert_ne!(edge7, 7);
        assert!(edge7 >= FRESH_HANDLES);
        assert_eq!(l.resolve(7), Some(("chrome".into(), 7)));
        assert_eq!(l.resolve(edge7), Some(("edge".into(), 7)));
        // A browser's tab whose own id is a fresh id already given out.
        let next = l.handle("chrome", edge7);
        assert_ne!(next, edge7);
        assert_eq!(l.resolve(next), Some(("chrome".into(), edge7)));
        assert_eq!(l.handle("edge", 8), 8);
        assert_eq!(l.handle("chrome", ACTIVE), ACTIVE, "never for the sentinel");
        assert!(l.resolve(ACTIVE).is_none());

        // A session's tabs, by the ids it sees, the current lease's first.
        l.insert(lease("s1", "chrome", "blue"));
        l.insert(lease("s1", "edge", "blue"));
        l.with_tab("l_s1_chrome", 7, |t| {
            t.navigated(Some("https://c.test/".into()), None)
        });
        l.with_tab("l_s1_edge", 7, |t| {
            t.navigated(Some("https://e.test/".into()), None);
            t.private = true;
        });
        l.set_active("l_s1_edge", 7);
        let tabs = l.session_tabs("s1");
        assert_eq!(tabs.len(), 2);
        assert_eq!((tabs[0].id, tabs[0].browser.as_str()), (edge7, "edge"));
        assert!(tabs[0].active && tabs[0].info.private);
        assert_eq!((tabs[1].id, tabs[1].browser.as_str()), (7, "chrome"));
        assert!(!tabs[1].active);
        assert_eq!(
            l.session_tab("s1", edge7).unwrap().url.as_deref(),
            Some("https://e.test/")
        );
        assert!(l.session_tab("s2", edge7).is_none());

        // The browser restarted: its ids go, the other's stay.
        l.remove_browser("edge");
        assert!(l.resolve(edge7).is_none());
        assert_eq!(l.resolve(7), Some(("chrome".into(), 7)));
    }

    #[test]
    fn stops_refuse_for_a_minute_and_flag_other_sessions() {
        let l = Leases::default();
        let stop = l.stop("s1", "b1", Some("l_1"), "user");
        assert_eq!(stop.until - stop.at, STOP_MS);
        assert!(l.stopped("s1").is_some());
        assert!(l.stopped("s2").is_none());
        // Another session in that browser needs approval; elsewhere it does not.
        assert!(l.after_stop("b1", "s2"));
        assert!(!l.after_stop("b2", "s2"));
        // …unless the stopped session acted there too.
        l.note_stop_in("b2");
        assert!(l.after_stop("b2", "s2"));
        assert!(
            !l.after_stop("b1", "s1"),
            "the stopped one is refused instead"
        );
        // Resumed: it acts again, without the after-Stop approval.
        assert!(l.resume("s1"));
        assert!(!l.resume("s1"));
        assert!(l.stopped("s1").is_none());
        assert!(!l.after_stop("b1", "s1"));
        // A minute later nothing is left.
        l.stop("s3", "b1", None, "user");
        l.age_stops_for_test(STOP_MS + 1);
        assert!(l.stopped("s3").is_none());
        assert!(!l.after_stop("b1", "s2"));
        l.sweep();
        assert!(l.stops().is_empty());
    }

    #[test]
    fn actions_are_counted_per_session_and_site() {
        let l = Leases::default();
        for _ in 0..3 {
            l.count_action("s1", "https://x.test");
        }
        l.count_action("s2", "https://x.test");
        assert_eq!(l.recent_actions("s1", "https://x.test"), 3);
        assert_eq!(l.recent_actions("s1", "https://y.test"), 0);
        assert_eq!(l.recent_actions("s2", "https://x.test"), 1);
        l.reset_actions("s1", "https://x.test");
        assert_eq!(l.recent_actions("s1", "https://x.test"), 0);
    }
}
