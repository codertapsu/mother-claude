//! A ChatGPT conversation's history as the dashboard reads it: pages of
//! [`UiEvent`]s and live appends, with cursors as Claude's transcripts have.
//!
//! What was said is Codex's: it is read through `thread/items/list` when
//! somebody opens the conversation (which needs no writer, so one the
//! ChatGPT app has open can be read too), kept in memory while it is looked
//! at, and added to as items end. Nothing of it is written anywhere here.
//!
//! A cursor is the reading it belongs to and a place in it. After another
//! reading (Mother Claude restarted, or nobody looked for a while) an old
//! cursor says *start over*.

use std::collections::HashSet;
use std::sync::Mutex;

use serde_json::{json, Value};

use super::events;
use super::routes::rpc_error;
use super::rpc::RpcError;
use crate::claude::model::{TranscriptPage, UiEvent};
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws;
use crate::state::AppState;

/// Items asked for at once.
const PAGE: usize = 100;
/// At most this many are read, the newest: a very long conversation starts
/// further on (all of it is in the ChatGPT app).
const ITEMS_MAX: usize = 3000;
/// Places in one reading.
const PLACES: u64 = 1_000_000;
/// Events one page or replay carries.
const EVENTS_MAX: usize = 300;

/// The history of one conversation, in memory.
#[derive(Debug, Default)]
pub struct Log {
    /// Which reading it is.
    reading: u64,
    events: Vec<UiEvent>,
    ids: HashSet<String>,
    /// It is being read: what ends meanwhile waits here.
    meanwhile: Option<Vec<UiEvent>>,
}

/// A number no other reading has, larger than every earlier one: the time,
/// so one of an earlier run of Mother Claude is never met again.
fn next_reading() -> u64 {
    static LAST: Mutex<u64> = Mutex::new(0);
    let now = chrono::Utc::now().timestamp().max(1) as u64;
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    *last = now.max(*last + 1);
    *last
}

impl Log {
    /// The history of a conversation that begins now.
    pub fn new() -> Self {
        Self {
            reading: next_reading(),
            ..Self::default()
        }
    }

    fn being_read() -> Self {
        Self {
            meanwhile: Some(Vec::new()),
            ..Self::new()
        }
    }

    fn cursor(&self, at: usize) -> String {
        (self.reading * PLACES + at as u64).to_string()
    }

    /// The place a cursor names in this reading.
    fn place(&self, cursor: u64) -> Option<usize> {
        let at = (cursor % PLACES) as usize;
        (cursor / PLACES == self.reading && at <= self.events.len()).then_some(at)
    }

    /// Add events it does not have; the ones that are new.
    fn push(&mut self, events: Vec<UiEvent>) -> Vec<UiEvent> {
        let fresh: Vec<UiEvent> = events
            .into_iter()
            .filter(|e| self.ids.insert(e.id.clone()))
            .collect();
        self.events.extend(fresh.iter().cloned());
        fresh
    }

    /// The last `limit` events, or the ones before a cursor; *start over* for
    /// a cursor of another reading.
    fn page(&self, before: Option<u64>, limit: usize) -> TranscriptPage {
        let end = match before.map(|c| self.place(c)) {
            None => self.events.len(),
            Some(Some(at)) => at,
            Some(None) => {
                return TranscriptPage {
                    tail: self.cursor(self.events.len()),
                    reset: Some(true),
                    ..TranscriptPage::default()
                }
            }
        };
        let start = end.saturating_sub(limit.clamp(1, EVENTS_MAX));
        TranscriptPage {
            events: self.events[start..end].to_vec(),
            before: (start > 0).then(|| self.cursor(start)),
            tail: self.cursor(self.events.len()),
            reset: None,
        }
    }

    /// What came after a cursor; *start over* for one of another reading,
    /// or when it is too much.
    fn after(&self, cursor: u64) -> TranscriptPage {
        match self.place(cursor) {
            Some(at) if self.events.len() - at <= EVENTS_MAX => TranscriptPage {
                events: self.events[at..].to_vec(),
                before: None,
                tail: self.cursor(self.events.len()),
                reset: None,
            },
            _ => TranscriptPage {
                tail: self.cursor(self.events.len()),
                reset: Some(true),
                ..TranscriptPage::default()
            },
        }
    }
}

/// What a page is asked with (`GET /api/sessions/{id}/transcript`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Asked {
    pub before: Option<u64>,
    pub after: Option<u64>,
    pub limit: usize,
}

/// A page of the conversation, read from Codex when it is not here.
pub async fn page(state: &AppState, id: &str, asked: Asked) -> ApiResult<TranscriptPage> {
    ensure(state, id).await?;
    let page = state.chatgpt.threads.with_log(id, |log| {
        log.as_ref().map(|log| match asked.after {
            Some(after) => log.after(after),
            None => log.page(asked.before, asked.limit),
        })
    });
    page.flatten().ok_or_else(|| ApiError::no_such_session(id))
}

/// All that was said and done in the conversation, oldest first.
pub(super) async fn whole(state: &AppState, id: &str) -> ApiResult<Vec<UiEvent>> {
    ensure(state, id).await?;
    let all = state.chatgpt.threads.with_log(id, |log| {
        let log = log.as_ref()?;
        Some(log.events.clone())
    });
    all.flatten().ok_or_else(|| ApiError::no_such_session(id))
}

/// A picture the conversation made: where Codex has it, and what it was made
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub turn: String,
    pub item: String,
    pub prompt: Option<String>,
}

/// The pictures it made, the newest first.
pub async fn made(state: &AppState, id: &str) -> ApiResult<Vec<Made>> {
    ensure(state, id).await?;
    let made = state.chatgpt.threads.with_log(id, |log| {
        let events = log.as_ref().map(|log| log.events.as_slice());
        made_in(events.unwrap_or_default())
    });
    made.ok_or_else(|| ApiError::no_such_session(id))
}

/// Those of a history ([`events::made_in`]), the newest first.
fn made_in(all: &[UiEvent]) -> Vec<Made> {
    let named = |d: events::Drawn<'_>| {
        let mut place = d.image.reference.rsplit('/').skip(1);
        Some(Made {
            item: place.next()?.to_string(),
            turn: place.next()?.to_string(),
            prompt: Some(d.prompt.to_string()).filter(|p| !p.trim().is_empty()),
        })
    };
    let made = events::made_in(all).into_iter().filter_map(named);
    let mut made: Vec<Made> = made.collect();
    made.reverse();
    made
}

/// Read it from Codex, unless it is here.
async fn ensure(state: &AppState, id: &str) -> ApiResult<()> {
    let threads = &state.chatgpt.threads;
    let one = threads
        .reading(id)
        .ok_or_else(|| ApiError::no_such_session(id))?;
    let one = one.lock_owned().await;
    let here = threads.with_log(id, |log| log.is_some());
    match here {
        Some(true) => return Ok(()),
        Some(false) => {}
        None => return Err(ApiError::no_such_session(id)),
    }
    // In a task of its own: when who asked goes away (a page closed while it
    // loaded), the history would count as being read for good.
    let (state, id) = (state.clone(), id.to_string());
    let read = tokio::spawn(async move {
        let _one = one;
        load(&state, &id).await
    });
    read.await
        .unwrap_or_else(|e| Err(ApiError::internal(e.to_string())))
}

async fn load(state: &AppState, id: &str) -> ApiResult<()> {
    let threads = &state.chatgpt.threads;
    threads.with_log(id, |log| *log = Some(Log::being_read()));
    let read = read(state, id).await;
    let failed = threads.with_log(id, |log| match read {
        Ok(events) => {
            if let Some(log) = log {
                let meanwhile = log.meanwhile.take().unwrap_or_default();
                log.push(events);
                log.push(meanwhile);
            }
            None
        }
        Err(e) => {
            *log = None;
            Some(e)
        }
    });
    match failed.flatten() {
        None => Ok(()),
        Some(e) => Err(rpc_error(e)),
    }
}

/// All its items, oldest first.
async fn read(state: &AppState, id: &str) -> Result<Vec<UiEvent>, RpcError> {
    let cwd = state.chatgpt.threads.cwd_of(id);
    let mut newest_first: Vec<Vec<UiEvent>> = Vec::new();
    let mut cursor: Option<Value> = None;
    let mut items = 0;
    loop {
        let mut params = json!({
            "threadId": id, "limit": PAGE, "sortDirection": "desc", "deferImages": true,
        });
        if let Some(c) = &cursor {
            params["cursor"] = c.clone();
        }
        let answer = match state
            .chatgpt
            .rpc
            .call(state, "thread/items/list", params)
            .await
        {
            Ok(a) => a,
            // Nothing was said in it yet: Codex writes a conversation down
            // with its first turn.
            Err(RpcError::Refused { message, .. })
                if items == 0
                    && (message.contains("not found") || message.contains("no rollout")) =>
            {
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        let page = answer
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        items += page.len();
        for entry in &page {
            let turn = entry.get("turnId").and_then(Value::as_str).unwrap_or("");
            let Some(item) = entry.get("item") else {
                continue;
            };
            newest_first.push(events::events_of(id, turn, item, cwd.as_deref()));
        }
        cursor = answer
            .get("nextCursor")
            .filter(|c| !c.is_null())
            .cloned()
            .filter(|_| !page.is_empty() && items < ITEMS_MAX);
        if cursor.is_none() {
            break;
        }
    }
    Ok(newest_first.into_iter().rev().flatten().collect())
}

/// Something happened in it: kept when it is looked at, and sent to who
/// watches.
pub fn append(state: &AppState, id: &str, events: Vec<UiEvent>) {
    if events.is_empty() {
        return;
    }
    let out = state.chatgpt.threads.with_log(id, |log| {
        let log = log.as_mut()?;
        if let Some(meanwhile) = &mut log.meanwhile {
            meanwhile.extend(events);
            return None;
        }
        let fresh = log.push(events);
        (!fresh.is_empty()).then(|| (fresh, log.cursor(log.events.len())))
    });
    if let Some((events, tail)) = out.flatten() {
        ws::publish_transcript(state, id, events, tail);
    }
}

/// `sub{since}`: what came after the cursor. `None`: not one of ours, or it
/// cannot be read now.
pub async fn replay(state: &AppState, id: &str, since: u64) -> Option<TranscriptPage> {
    page(
        state,
        id,
        Asked {
            after: Some(since),
            ..Asked::default()
        },
    )
    .await
    .map_err(|e| tracing::debug!(session = %id, code = %e.code, "a conversation could not be read"))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: usize) -> UiEvent {
        UiEvent {
            id: format!("e{id}"),
            ..UiEvent::default()
        }
    }

    fn log_of(n: usize) -> Log {
        let mut log = Log::new();
        log.push((0..n).map(event).collect());
        log
    }

    fn ids(p: &TranscriptPage) -> Vec<&str> {
        p.events.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn its_pictures_are_the_ones_it_made_the_newest_first() {
        let id = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";
        let item = |turn: &str, item: Value| events::events_of(id, turn, &item, None);
        let picture = |n: &str, words: &str| {
            json!({ "type": "imageGeneration", "id": n, "status": "completed",
                    "revisedPrompt": words, "savedPath": format!("/g/{n}.png") })
        };
        let all: Vec<UiEvent> = [
            // One the person showed it, and one a tool answered.
            item(
                "t1",
                json!({ "type": "userMessage", "id": "u1", "content": [
                    { "type": "text", "text": "Like this" },
                    { "type": "image", "url": "data:image/png;base64,QUJD" }] }),
            ),
            item("t1", picture("p1", "A rocket")),
            item(
                "t1",
                json!({ "type": "mcpToolCall", "id": "m1", "server": "x", "tool": "shot",
                    "status": "completed", "arguments": {}, "result": { "content": [
                        { "type": "image", "data": "QUJD", "mimeType": "image/png" }] } }),
            ),
            item(
                "t2",
                json!({ "type": "imageGeneration", "id": "p2", "status": "failed",
                    "failure": { "message": "No." } }),
            ),
            item("t2", picture("p3", "")),
            // One the person shows it next is none of its own.
            item(
                "t3",
                json!({ "type": "userMessage", "id": "u2", "content": [
                    { "type": "image", "url": "data:image/png;base64,QUJD" }] }),
            ),
        ]
        .concat();
        let made = made_in(&all);
        let names: Vec<_> = made.iter().map(|m| (&*m.turn, &*m.item)).collect();
        assert_eq!(names, [("t2", "p3"), ("t1", "p1")]);
        assert_eq!(made[1].prompt.as_deref(), Some("A rocket"));
        assert_eq!(made[0].prompt, None);
    }

    #[test]
    fn pages_go_back_from_the_end() {
        let log = log_of(5);
        let last = log.page(None, 2);
        assert_eq!(ids(&last), ["e3", "e4"]);
        let before: u64 = last.before.as_ref().unwrap().parse().unwrap();
        let older = log.page(Some(before), 2);
        assert_eq!(ids(&older), ["e1", "e2"]);
        let before: u64 = older.before.as_ref().unwrap().parse().unwrap();
        let first = log.page(Some(before), 10);
        assert_eq!((ids(&first), &first.before), (vec!["e0"], &None));
        assert_eq!(first.tail, last.tail);
        assert_eq!(log_of(0).page(None, 10).events.len(), 0);
    }

    #[test]
    fn a_cursor_gets_what_came_after_it() {
        let mut log = log_of(2);
        let at: u64 = log.page(None, 10).tail.parse().unwrap();
        assert!(log.after(at).events.is_empty());
        let fresh = log.push(vec![event(1), event(2)]);
        assert_eq!(fresh.len(), 1, "one it has is not added again");
        let after = log.after(at);
        assert_eq!((ids(&after), after.reset), (vec!["e2"], None));
    }

    #[test]
    fn a_cursor_of_another_reading_starts_over() {
        let old: u64 = log_of(3).page(None, 1).tail.parse().unwrap();
        let log = log_of(3);
        let after = log.after(old);
        assert_eq!((after.events.len(), after.reset), (0, Some(true)));
        let older = log.page(Some(old), 5);
        assert_eq!((older.events.len(), older.reset), (0, Some(true)));
        // Nor does one that asks for too much at once get it.
        let long = log_of(EVENTS_MAX + 5);
        let start = long.reading * PLACES;
        assert_eq!(long.after(start).reset, Some(true));
        assert_eq!(long.after(start + 5).events.len(), EVENTS_MAX);
    }

    #[test]
    fn every_reading_is_another() {
        let a = next_reading();
        assert!(next_reading() > a);
    }
}
