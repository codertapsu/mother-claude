//! A team's thread (docs/TEAMS.md "Team messages"): what its roles and the
//! user wrote to each other through Mother Claude — `team_send` and the
//! Teams page — oldest first.
//!
//! It is Mother Claude's own record, `<app data dir>/threads/<team id>.json`
//! (0600, atomic): the last [`KEPT`] messages, each at most [`TEXT_MAX`]
//! characters, and with each the roles it has not reached yet. A role that
//! was not running, or whose session is paused, gets what waits for it with
//! its next start or when it goes on (`delegation::flush_waiting`, the
//! launcher's opening message). The thread goes away with its team; the
//! board stays with the project.
//!
//! Two deliveries never carry the same message to the same role: whoever
//! delivers takes the messages out first ([`Claim`]), and they wait again
//! when the claim is dropped without having reached the role.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::links::TeamName;

/// Messages kept per team.
pub const KEPT: usize = 200;
/// The longest message, in characters.
pub const TEXT_MAX: usize = 4_000;
/// `from` of a message the user wrote.
pub const USER: &str = "user";
/// `to` of a message for every other role.
pub const ALL: &str = "all";
/// A role may send this many messages in [`RATE_WINDOW_MS`].
pub const RATE_MAX: usize = 30;
pub const RATE_WINDOW_MS: i64 = 10 * 60_000;

/// One message of a team's thread.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Message {
    /// Its number in the thread, from 1.
    pub id: u64,
    pub at: i64,
    /// The role that wrote it, or [`USER`].
    pub from: String,
    /// The team whose lead wrote it, when that is another one of the same
    /// application: `from` is that session's name then ("shop-pay/lead").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_team: Option<TeamName>,
    /// The role it is for, or [`ALL`].
    pub to: String,
    /// The team whose lead it is for, when that is another one: `to` is that
    /// session's name then, and nothing waits here (it does in that team's
    /// own thread).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_team: Option<TeamName>,
    /// The task it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    /// The goal it is about: another team's lead writes about its own task.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    pub text: String,
    /// The roles it has not reached yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<String>,
    /// Who wrote it for the user ("desktop", a device's name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Its sender may not write to a session that runs without permission
    /// prompts: a role whose session does gets it only once it asks again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub restricted: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Message {
    pub fn from_user(&self) -> bool {
        self.from == USER
    }

    /// Who wrote it, by the name its session has in `team`'s thread.
    pub fn named(&self, team: &str) -> String {
        match &self.from_team {
            Some(_) => self.from.clone(),
            None => format!("{team}/{}", self.from),
        }
    }

    pub fn waits_for(&self, role: &str) -> bool {
        self.waiting.iter().any(|r| r == role)
    }
}

/// A team's thread, as it is kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Thread {
    /// The number the next message gets.
    pub next_id: u64,
    pub messages: Vec<Message>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Thread {
    /// Add a message (its id is given here); the oldest go when more than
    /// [`KEPT`] are kept, one that still waits for a role last.
    fn push(&mut self, mut m: Message) -> Message {
        self.next_id = self
            .next_id
            .max(self.messages.iter().map(|x| x.id + 1).max().unwrap_or(1))
            .max(1);
        m.id = self.next_id;
        self.next_id += 1;
        self.messages.push(m.clone());
        while self.messages.len() > KEPT {
            let at = self
                .messages
                .iter()
                .position(|x| x.waiting.is_empty())
                .unwrap_or(0);
            self.messages.remove(at);
        }
        m
    }

    /// The messages that wait for `role`, oldest first.
    pub fn waiting_for(&self, role: &str) -> Vec<Message> {
        self.messages
            .iter()
            .filter(|m| m.waits_for(role))
            .cloned()
            .collect()
    }

    /// The roles a message waits for.
    pub fn waiting_roles(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for m in &self.messages {
            for r in &m.waiting {
                if !out.contains(r) {
                    out.push(r.clone());
                }
            }
        }
        out
    }

    /// Messages `ids` reached `role`: the ones that changed.
    fn reached(&mut self, role: &str, ids: &[u64]) -> Vec<Message> {
        let mut out = Vec::new();
        for m in &mut self.messages {
            if ids.contains(&m.id) && m.waits_for(role) {
                m.waiting.retain(|r| r != role);
                out.push(m.clone());
            }
        }
        out
    }
}

#[derive(Debug, Default)]
struct Inner {
    threads: HashMap<String, Thread>,
    /// `(team, role, message)` being delivered now.
    flying: HashSet<(String, String, u64)>,
    /// When each role last sent, per `(team, role)`.
    sent: HashMap<(String, String), VecDeque<i64>>,
}

/// Every team's thread (`state.teams.threads`).
#[derive(Debug, Default)]
pub struct ThreadStore {
    dir: Option<PathBuf>,
    inner: Mutex<Inner>,
}

impl ThreadStore {
    /// The threads of the app data dir (`None`: memory only).
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            dir: data_dir.map(|d| d.join("threads")),
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A team's file; never a path made from anything but a team id.
    fn path(&self, team: &str) -> Option<PathBuf> {
        if !super::teams::is_team_id(team) {
            return None;
        }
        self.dir.as_ref().map(|d| d.join(format!("{team}.json")))
    }

    fn load<'a>(&self, inner: &'a mut Inner, team: &str) -> &'a mut Thread {
        inner.threads.entry(team.to_string()).or_insert_with(|| {
            self.path(team)
                .and_then(|p| crate::persist::read_json::<Thread>(&p))
                .unwrap_or_default()
        })
    }

    fn save(&self, team: &str, thread: &Thread) {
        if let Some(path) = self.path(team) {
            if let Err(e) = crate::persist::write_json_private(&path, thread) {
                tracing::warn!(error = %e, "could not save a team's thread");
            }
        }
    }

    /// Read a team's thread.
    pub fn read<R>(&self, team: &str, f: impl FnOnce(&Thread) -> R) -> R {
        let mut inner = self.lock();
        f(self.load(&mut inner, team))
    }

    /// A team's messages, oldest first.
    pub fn messages(&self, team: &str) -> Vec<Message> {
        self.read(team, |t| t.messages.clone())
    }

    /// Add a message that waits for `m.waiting`, each of them taken for
    /// delivery at once: the message as kept, and a claim per role.
    pub fn post(&self, team: &str, m: Message) -> (Message, Vec<Claim<'_>>) {
        let mut inner = self.lock();
        let thread = self.load(&mut inner, team);
        let kept = thread.push(m);
        self.save(team, thread);
        let mut claims = Vec::new();
        for role in &kept.waiting {
            inner
                .flying
                .insert((team.to_string(), role.clone(), kept.id));
            claims.push(Claim {
                store: self,
                team: team.to_string(),
                role: role.clone(),
                messages: vec![kept.clone()],
            });
        }
        (kept, claims)
    }

    /// The messages that wait for `role` and nobody is delivering, taken
    /// for delivery.
    pub fn claim(&self, team: &str, role: &str) -> Claim<'_> {
        let mut inner = self.lock();
        let waiting = self.load(&mut inner, team).waiting_for(role);
        let mut messages = Vec::new();
        for m in waiting {
            if inner
                .flying
                .insert((team.to_string(), role.to_string(), m.id))
            {
                messages.push(m);
            }
        }
        Claim {
            store: self,
            team: team.to_string(),
            role: role.to_string(),
            messages,
        }
    }

    /// The roles of a team a message waits for.
    pub fn waiting_roles(&self, team: &str) -> Vec<String> {
        self.read(team, Thread::waiting_roles)
    }

    /// Nothing waits for `role` any more (it left the team): the messages
    /// that changed.
    pub fn forget_role(&self, team: &str, role: &str) -> Vec<Message> {
        let mut inner = self.lock();
        let thread = self.load(&mut inner, team);
        let ids: Vec<u64> = thread.waiting_for(role).iter().map(|m| m.id).collect();
        let changed = thread.reached(role, &ids);
        if !changed.is_empty() {
            self.save(team, thread);
        }
        changed
    }

    /// Whether role `sender` may send now ([`RATE_MAX`] in
    /// [`RATE_WINDOW_MS`]), counting this one; else the seconds until it
    /// may.
    pub fn allow(&self, team: &str, sender: &str, now: i64) -> Result<(), u64> {
        let mut inner = self.lock();
        let times = inner
            .sent
            .entry((team.to_string(), sender.to_string()))
            .or_default();
        while times.front().is_some_and(|t| now - *t >= RATE_WINDOW_MS) {
            times.pop_front();
        }
        if times.len() >= RATE_MAX {
            let wait = times.front().map_or(0, |t| RATE_WINDOW_MS - (now - *t));
            return Err((wait.max(0) as u64).div_ceil(1000).max(1));
        }
        times.push_back(now);
        Ok(())
    }

    /// Forget a team's thread (the team is removed).
    pub fn remove(&self, team: &str) {
        let mut inner = self.lock();
        inner.threads.remove(team);
        inner.flying.retain(|(t, _, _)| t != team);
        inner.sent.retain(|(t, _), _| t != team);
        if let Some(path) = self.path(team) {
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(error = %e, "could not remove a team's thread");
                }
            }
        }
    }

    fn release(&self, team: &str, role: &str, ids: &[u64]) {
        let mut inner = self.lock();
        for id in ids {
            inner
                .flying
                .remove(&(team.to_string(), role.to_string(), *id));
        }
    }

    fn mark_reached(&self, team: &str, role: &str, ids: &[u64]) -> Vec<Message> {
        let mut inner = self.lock();
        for id in ids {
            inner
                .flying
                .remove(&(team.to_string(), role.to_string(), *id));
        }
        // A team removed meanwhile has no thread to bring back.
        if !inner.threads.contains_key(team) {
            return Vec::new();
        }
        let thread = self.load(&mut inner, team);
        let changed = thread.reached(role, ids);
        if !changed.is_empty() {
            self.save(team, thread);
        }
        changed
    }
}

/// Messages taken out for delivery to one role: no other delivery carries
/// them meanwhile. Dropped, the ones that did not reach it wait again.
#[derive(Debug)]
pub struct Claim<'a> {
    store: &'a ThreadStore,
    team: String,
    role: String,
    messages: Vec<Message>,
}

impl Claim<'_> {
    pub fn role(&self) -> &str {
        &self.role
    }

    /// What was taken, oldest first.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Keep only the first `n`: the rest wait again now.
    pub fn keep_first(&mut self, n: usize) {
        if n >= self.messages.len() {
            return;
        }
        let rest: Vec<u64> = self.messages.drain(n..).map(|m| m.id).collect();
        self.store.release(&self.team, &self.role, &rest);
    }

    /// Keep only the messages `keep` names: the others wait again now.
    pub fn retain(&mut self, mut keep: impl FnMut(&Message) -> bool) {
        let mut rest: Vec<u64> = Vec::new();
        self.messages.retain(|m| {
            let kept = keep(m);
            if !kept {
                rest.push(m.id);
            }
            kept
        });
        if !rest.is_empty() {
            self.store.release(&self.team, &self.role, &rest);
        }
    }

    /// The first `n` reached the role (the rest wait again): the messages
    /// as they are kept now.
    pub fn reached_first(mut self, n: usize) -> Vec<Message> {
        let n = n.min(self.messages.len());
        let ids: Vec<u64> = self.messages.drain(..n).map(|m| m.id).collect();
        self.store.mark_reached(&self.team, &self.role, &ids)
    }

    /// All of them reached the role.
    pub fn reached(self) -> Vec<Message> {
        let n = self.messages.len();
        self.reached_first(n)
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let ids: Vec<u64> = self.messages.iter().map(|m| m.id).collect();
        self.store.release(&self.team, &self.role, &ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAM: &str = "tm_0123456789ab";

    fn msg(from: &str, to: &str, waiting: &[&str], text: &str) -> Message {
        Message {
            at: 1,
            from: from.into(),
            to: to.into(),
            text: text.into(),
            waiting: waiting.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_message_waits_for_each_role_until_it_reached_it() {
        let store = ThreadStore::new(None);
        let (first, claims) = store.post(TEAM, msg("lead", ALL, &["frontend", "backend"], "Hi"));
        assert_eq!(first.id, 1);
        assert_eq!(claims.len(), 2);
        // Taken for delivery: nobody else carries it meanwhile.
        assert!(store.claim(TEAM, "frontend").is_empty());
        assert_eq!(
            store.waiting_roles(TEAM),
            ["frontend", "backend"],
            "it waits until it reached them"
        );
        let mut claims = claims.into_iter();
        let (fe, be) = (claims.next().unwrap(), claims.next().unwrap());
        assert_eq!((fe.role(), be.role()), ("frontend", "backend"));
        let changed = fe.reached();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].waiting, ["backend"]);
        // The backend's delivery failed: it waits again, and the next
        // delivery takes it.
        drop(be);
        let again = store.claim(TEAM, "backend");
        assert_eq!(again.messages().len(), 1);
        assert_eq!(again.messages()[0].text, "Hi");
        assert!(again.reached()[0].waiting.is_empty());
        assert!(store.waiting_roles(TEAM).is_empty());
        assert!(store.claim(TEAM, "backend").is_empty());
    }

    #[test]
    fn a_claim_lets_go_of_what_its_role_may_not_get_now() {
        let store = ThreadStore::new(None);
        let phone = Message {
            restricted: true,
            ..msg(USER, "backend", &["backend"], "from a phone")
        };
        drop(store.post(TEAM, phone));
        drop(store.post(TEAM, msg("lead", "backend", &["backend"], "from the lead")));
        drop(store.post(TEAM, msg(USER, "backend", &["backend"], "from the desk")));
        let mut claim = store.claim(TEAM, "backend");
        assert_eq!(claim.messages().len(), 3);
        claim.retain(|m| !m.restricted);
        let texts: Vec<&str> = claim.messages().iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["from the lead", "from the desk"], "in order");
        // What it let go of waits again at once, for another delivery.
        let other = store.claim(TEAM, "backend");
        assert_eq!(other.messages().len(), 1);
        assert_eq!(other.messages()[0].text, "from a phone");
        drop(other);
        assert_eq!(claim.reached().len(), 2);
        let left = store.messages(TEAM);
        assert!(left[0].waits_for("backend") && left[0].restricted);
        assert!(!left[1].waits_for("backend") && !left[2].waits_for("backend"));
        // Kept only where it says something.
        let kept = serde_json::to_value(&left).unwrap();
        assert_eq!(kept[0]["restricted"], true);
        assert!(kept[1].get("restricted").is_none(), "{kept}");
    }

    #[test]
    fn a_claim_hands_over_in_order_and_gives_the_rest_back() {
        let store = ThreadStore::new(None);
        for text in ["one", "two", "three"] {
            let (_, claims) = store.post(TEAM, msg("frontend", "lead", &["lead"], text));
            drop(claims);
        }
        let mut claim = store.claim(TEAM, "lead");
        assert_eq!(
            claim
                .messages()
                .iter()
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        // An opening that carries only two: the third waits again at once.
        claim.keep_first(2);
        let third = store.claim(TEAM, "lead");
        assert_eq!(third.messages().len(), 1);
        assert_eq!(third.messages()[0].text, "three");
        drop(third);
        // Only the first got through.
        assert_eq!(claim.reached_first(1).len(), 1);
        let left = store.claim(TEAM, "lead");
        assert_eq!(
            left.messages()
                .iter()
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>(),
            ["two", "three"]
        );
    }

    #[test]
    fn the_thread_is_kept_private_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThreadStore::new(Some(dir.path()));
        let (m, claims) = store.post(
            TEAM,
            Message {
                task: Some(3),
                by: Some("desktop".into()),
                ..msg(USER, "backend", &["backend"], "Which port?")
            },
        );
        drop(claims);
        let path = dir.path().join("threads").join(format!("{TEAM}.json"));
        assert!(path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // A new run reads it back, what waits included.
        let again = ThreadStore::new(Some(dir.path()));
        assert_eq!(again.messages(TEAM), vec![m.clone()]);
        assert_eq!(again.waiting_roles(TEAM), ["backend"]);
        let (next, claims) = again.post(TEAM, msg("backend", "lead", &[], "8080"));
        drop(claims);
        assert_eq!(next.id, m.id + 1, "numbers go on");
        // Written as the page reads it: camelCase, nothing empty.
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["nextId"], 3);
        assert_eq!(
            v["messages"][0],
            serde_json::json!({
                "id": 1, "at": 1, "from": "user", "to": "backend", "task": 3,
                "text": "Which port?", "waiting": ["backend"], "by": "desktop"
            })
        );
        assert_eq!(
            v["messages"][1],
            serde_json::json!({ "id": 2, "at": 1, "from": "backend", "to": "lead", "text": "8080" })
        );
        // Removed with its team.
        again.remove(TEAM);
        assert!(!path.exists());
        assert!(again.messages(TEAM).is_empty());
        // Never a file from anything but a team id.
        let odd = ThreadStore::new(Some(dir.path()));
        let (_, claims) = odd.post("../escape", msg("a", "b", &[], "x"));
        drop(claims);
        assert!(!dir.path().join("escape.json").exists());
        assert_eq!(
            std::fs::read_dir(dir.path().join("threads"))
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn the_oldest_messages_go_and_one_that_waits_goes_last() {
        let store = ThreadStore::new(None);
        let (_, c) = store.post(TEAM, msg("frontend", "scout", &["scout"], "waits"));
        drop(c);
        for i in 0..KEPT + 5 {
            let (_, c) = store.post(TEAM, msg("lead", "frontend", &[], &format!("m{i}")));
            drop(c);
        }
        let kept = store.messages(TEAM);
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept[0].text, "waits", "it has not reached its role yet");
        assert_eq!(kept[1].text, "m6");
        assert_eq!(kept.last().unwrap().id, KEPT as u64 + 6);
    }

    #[test]
    fn a_role_sends_so_many_messages_in_ten_minutes() {
        let store = ThreadStore::new(None);
        for i in 0..RATE_MAX as i64 {
            assert_eq!(store.allow(TEAM, "frontend", 1_000 + i), Ok(()));
        }
        assert_eq!(
            store.allow(TEAM, "frontend", 2_000),
            Err(599),
            "the seconds until the first one is ten minutes old"
        );
        // Each role and each team counts for itself.
        assert_eq!(store.allow(TEAM, "backend", 2_000), Ok(()));
        assert_eq!(store.allow("tm_ba9876543210", "frontend", 2_000), Ok(()));
        // Ten minutes after the first, one more.
        assert_eq!(
            store.allow(TEAM, "frontend", 1_000 + RATE_WINDOW_MS),
            Ok(())
        );
        assert!(store
            .allow(TEAM, "frontend", 1_000 + RATE_WINDOW_MS)
            .is_err());
    }
}
