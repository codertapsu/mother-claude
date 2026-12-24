//! What the paired computers have, as each said last: asked of a computer
//! that is on, lets this one see its sessions and lists the capability
//! ([`super::CAPABILITY`]). Kept in memory only, and good for a while: while
//! somebody looks at it each is asked again after twenty seconds
//! ([`FRESH`]), otherwise after five minutes, so that a choice between
//! computers always has something to go by.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{Resources, CAPABILITY, PEER_PATH};
use crate::machines::grants::Grant;
use crate::machines::store::PeerRecord;
use crate::machines::transport::PathKind;
use crate::machines::{self as m};
use crate::state::AppState;

/// An answer this young is as good as a new one to somebody who looks.
pub const FRESH: Duration = Duration::from_secs(20);
/// How old it gets while nobody does.
const KEPT: Duration = Duration::from_secs(5 * 60);
/// How long a computer may take to answer.
const ANSWER_IN: Duration = Duration::from_secs(6);

/// What a computer said it has, and when.
#[derive(Clone, Debug)]
pub struct Heard {
    pub what: Arc<Resources>,
    at: Instant,
    /// Epoch ms, by this computer's clock.
    pub heard_at: i64,
}

/// The paired computers' last answers.
#[derive(Debug, Default)]
pub struct Peers {
    heard: Mutex<HashMap<String, Heard>>,
    /// Why the last question was not answered; none when it was.
    refused: Mutex<HashMap<String, Silent>>,
    /// One question at a time to each.
    asking: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Why nothing (new) is heard from a computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Silent {
    /// Computers is off here.
    OffHere,
    /// Computers is off there.
    OffThere,
    Offline,
    /// Its Mother Claude does not say it yet.
    Update,
    /// It does not let this computer see it.
    NotAllowed,
    /// It has not answered yet.
    Unheard,
}

/// Why `peer` cannot be asked now; `None`: it can.
fn silent(state: &AppState, peer: &PeerRecord) -> Option<Silent> {
    let link = state.machines.link(&peer.id);
    let lan = link.path == Some(PathKind::Lan);
    let sees = peer.their_grants.is_none_or(|g| g.allows(Grant::View, lan));
    if !state.machines.enabled() {
        Some(Silent::OffHere)
    } else if !link.online {
        Some(Silent::Offline)
    } else if !m::versions::may_have(peer, CAPABILITY) {
        Some(Silent::Update)
    } else if !sees {
        Some(Silent::NotAllowed)
    } else {
        None
    }
}

impl Peers {
    /// What `machine` said last, however long ago; none when it never did.
    pub fn last(&self, machine: &str) -> Option<Heard> {
        lock(&self.heard).get(machine).cloned()
    }

    /// Forget a computer that is not paired any more.
    pub fn forget(&self, machine: &str) {
        lock(&self.heard).remove(machine);
        lock(&self.refused).remove(machine);
        lock(&self.asking).remove(machine);
    }

    fn turn_of(&self, machine: &str) -> Arc<tokio::sync::Mutex<()>> {
        lock(&self.asking)
            .entry(machine.to_string())
            .or_default()
            .clone()
    }
}

/// What `peer` has: what it said within `within`, else it is asked now — and
/// when it does not answer, what it said last.
pub async fn of(state: &AppState, peer: &PeerRecord, within: Duration) -> Option<Heard> {
    let peers = &state.machines.resources.peers;
    let since = |t: Instant| peers.last(&peer.id).filter(|h| h.at >= t);
    let asked = Instant::now();
    if let Some(h) = asked.checked_sub(within).and_then(since) {
        return Some(h);
    }
    match silent(state, peer) {
        None => {}
        // What it said before is not this computer's to keep either.
        Some(Silent::NotAllowed) => {
            peers.forget(&peer.id);
            return None;
        }
        Some(_) => return peers.last(&peer.id),
    }
    let turn = peers.turn_of(&peer.id);
    let _one = turn.lock().await;
    // Somebody else asked while this one waited.
    if let Some(h) = since(asked) {
        return Some(h);
    }
    let answer = m::moves::call(state, &peer.id, "GET", PEER_PATH, None, "", ANSWER_IN).await;
    let refused = match answer {
        Ok((200, v)) => match serde_json::from_value::<Resources>(v) {
            Ok(r) => return Some(learn(state, &peer.id, r.tidy())),
            Err(_) => Silent::Unheard,
        },
        // It had not said yet what it can do, and does not know the question.
        Ok((404, _)) => Silent::Update,
        Ok((_, v)) => match v.pointer("/error/code").and_then(|c| c.as_str()) {
            Some("machines_off") => Silent::OffThere,
            Some("grant_missing") => Silent::NotAllowed,
            _ => Silent::Unheard,
        },
        Err(_) => Silent::Unheard,
    };
    tracing::debug!(?refused, "a paired computer did not say what it has");
    if refused == Silent::NotAllowed {
        lock(&peers.heard).remove(&peer.id);
    }
    lock(&peers.refused).insert(peer.id.clone(), refused);
    peers.last(&peer.id)
}

fn learn(state: &AppState, machine: &str, what: Resources) -> Heard {
    let heard = Heard {
        what: Arc::new(what),
        at: Instant::now(),
        heard_at: chrono::Utc::now().timestamp_millis(),
    };
    let peers = &state.machines.resources.peers;
    lock(&peers.refused).remove(machine);
    let before = lock(&peers.heard).insert(machine.into(), heard.clone());
    // What can be done there changed, not only how busy it is.
    if before.is_none_or(|b| !b.what.can_do_the_same(&heard.what)) {
        m::publish(state, "resources");
    }
    heard
}

/// Ask it again in the background when what it said is getting old: after
/// each greeting it answered.
pub(in crate::machines) fn keep(state: &AppState, machine: &str) {
    let Some(peer) = state.machines.store_read(|f| f.peer(machine).cloned()) else {
        return;
    };
    let last = state.machines.resources.peers.last(machine);
    if last.is_some_and(|h| h.at.elapsed() < KEPT) || silent(state, &peer).is_some() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move { of(&state, &peer, KEPT).await });
}

/// One of the user's computers and what it has.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    pub machine: String,
    pub name: String,
    pub os: String,
    pub online: bool,
    /// What it said last; absent when it never did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has: Option<Arc<Resources>>,
    /// Epoch ms of that answer (this computer's: now).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heard_at: Option<i64>,
    /// Why it says nothing now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub silent: Option<Silent>,
}

/// `GET /api/machines/resources`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Computers {
    pub here: Computer,
    /// The paired ones, in the order they were paired.
    pub machines: Vec<Computer>,
}

/// Every computer of the user's and what it has, each asked again when what
/// it said is older than `within`.
pub async fn all(state: &AppState, within: Duration) -> Computers {
    let peers = state.machines.store_read(|f| f.peers.clone());
    let there = peers.iter().map(|p| async move {
        let heard = of(state, p, within).await;
        let refused = lock(&state.machines.resources.peers.refused)
            .get(&p.id)
            .copied();
        let silent = silent(state, p)
            .or(refused)
            .or_else(|| heard.is_none().then_some(Silent::Unheard));
        Computer {
            machine: p.id.clone(),
            name: p.display_name().to_string(),
            os: p.os.clone(),
            online: state.machines.link(&p.id).online,
            heard_at: heard.as_ref().map(|h| h.heard_at),
            has: heard.map(|h| h.what),
            silent,
        }
    });
    let (here, machines) = tokio::join!(super::here(state), futures_util::future::join_all(there));
    Computers {
        here: Computer {
            machine: m::self_id(state).unwrap_or_default(),
            name: m::this_name(state),
            os: m::protocol::this_os().to_string(),
            online: true,
            heard_at: Some(here.at),
            has: Some(Arc::new(here)),
            silent: None,
        },
        machines,
    }
}
