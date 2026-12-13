//! Where a Claude API request's time went, sent back as its
//! `Server-Timing` header (milliseconds), so a client can tell Mother
//! Claude's own work from Claude Code starting and from the model:
//!
//! * `mc`: Mother Claude's own work (reading the request, finding its
//!   conversation, handing the turn to Claude Code);
//! * `queue`: waiting for the conversation to finish its last turn;
//! * `open`: starting (or resuming) the conversation's Claude Code process,
//!   or handing a new conversation to one kept ready (its `desc` says so);
//! * `start`: Claude Code beginning the turn (its `system/init`) — most of a
//!   new process's start-up lands here;
//! * `ttft`: from then to the answer's first event (the API's first byte);
//! * `gen`: the rest of the answer, thinking included;
//! * `total`: from the request's arrival to the answer's end.
//!
//! A streamed answer's header goes out with its first event, so it stops
//! there (no `gen` or `total`). Phases that did not happen are left out.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::HeaderValue;

/// The header's name.
pub const HEADER: &str = "server-timing";

/// The instants of one request, filled in as it goes.
#[derive(Debug, Clone)]
pub struct Timing {
    arrived: Instant,
    queued: Duration,
    opened: Option<Duration>,
    /// It opened in a process kept ready.
    ready_process: bool,
    begun: Option<Instant>,
    ready: Option<Instant>,
    first: Option<Instant>,
    ended: Option<Instant>,
}

/// A request's timing, shared by the handler and the task that answers it.
#[derive(Debug, Clone)]
pub struct Clock(Arc<Mutex<Timing>>);

impl Default for Clock {
    fn default() -> Self {
        Self::starting_at(Instant::now())
    }
}

impl Clock {
    pub fn starting_at(arrived: Instant) -> Self {
        Self(Arc::new(Mutex::new(Timing {
            arrived,
            queued: Duration::ZERO,
            opened: None,
            ready_process: false,
            begun: None,
            ready: None,
            first: None,
            ended: None,
        })))
    }

    fn with<R>(&self, f: impl FnOnce(&mut Timing) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Time spent waiting for the conversation.
    pub fn queued(&self, d: Duration) {
        self.with(|t| t.queued += d);
    }

    /// Time spent starting the conversation's Claude Code process —
    /// `ready_process`: handing it to one kept ready.
    pub fn opened(&self, d: Duration, ready_process: bool) {
        self.with(|t| {
            t.opened = Some(t.opened.unwrap_or_default() + d);
            t.ready_process |= ready_process;
        });
    }

    /// The turn is in Claude Code's hands.
    pub fn begun(&self, at: Instant) {
        self.with(|t| t.begun = Some(at));
    }

    /// Claude Code began the turn (the first `system/init` after it was
    /// handed over).
    pub fn ready(&self, at: Instant) {
        self.with(|t| {
            if t.begun.is_some() && t.ready.is_none() {
                t.ready = Some(at);
            }
        });
    }

    /// The answer's first event.
    pub fn first(&self, at: Instant) {
        self.with(|t| {
            if t.first.is_none() {
                t.first = Some(at);
            }
        });
    }

    /// The answer is whole.
    pub fn ended(&self, at: Instant) {
        self.with(|t| t.ended = Some(at));
    }

    /// The header of a whole answer, once the turn was handed to Claude
    /// Code.
    pub fn header(&self) -> Option<HeaderValue> {
        HeaderValue::from_str(&self.with(|t| t.value(true))?).ok()
    }

    /// The header of a streamed answer, which goes out with its first
    /// event: up to that event, however far the answer got since.
    pub fn stream_header(&self) -> Option<HeaderValue> {
        HeaderValue::from_str(&self.with(|t| t.value(false))?).ok()
    }
}

impl Timing {
    fn value(&self, whole: bool) -> Option<String> {
        let begun = self.begun?;
        let ms = |d: Duration| d.as_millis();
        let opened = self.opened.unwrap_or_default();
        let own = begun
            .saturating_duration_since(self.arrived)
            .saturating_sub(self.queued)
            .saturating_sub(opened);
        let mut parts = vec![format!("mc;dur={};desc=\"Mother Claude\"", ms(own))];
        if !self.queued.is_zero() {
            parts.push(format!(
                "queue;dur={};desc=\"waiting for the conversation\"",
                ms(self.queued)
            ));
        }
        if let Some(o) = self.opened {
            let desc = if self.ready_process {
                "a ready Claude Code"
            } else {
                "starting Claude Code"
            };
            parts.push(format!("open;dur={};desc=\"{desc}\"", ms(o)));
        }
        if let Some(r) = self.ready {
            parts.push(format!(
                "start;dur={};desc=\"Claude Code beginning the turn\"",
                ms(r.saturating_duration_since(begun))
            ));
        }
        if let Some(f) = self.first {
            parts.push(format!(
                "ttft;dur={};desc=\"first token\"",
                ms(f.saturating_duration_since(self.ready.unwrap_or(begun)))
            ));
        }
        if !whole {
            return Some(parts.join(", "));
        }
        if let (Some(f), Some(e)) = (self.first, self.ended) {
            parts.push(format!(
                "gen;dur={};desc=\"the rest of the answer\"",
                ms(e.saturating_duration_since(f))
            ));
        }
        if let Some(e) = self.ended {
            parts.push(format!(
                "total;dur={}",
                ms(e.saturating_duration_since(self.arrived))
            ));
        }
        Some(parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn a_whole_answer_names_every_phase() {
        let t0 = Instant::now();
        let c = Clock::starting_at(t0);
        c.queued(Duration::from_millis(40));
        c.opened(Duration::from_millis(300), false);
        c.begun(at(t0, 360));
        c.ready(at(t0, 1_360));
        c.ready(at(t0, 9_000)); // a later turn's init changes nothing
        c.first(at(t0, 3_360));
        c.first(at(t0, 4_000));
        c.ended(at(t0, 7_360));
        assert_eq!(
            c.header().unwrap().to_str().unwrap(),
            "mc;dur=20;desc=\"Mother Claude\", \
             queue;dur=40;desc=\"waiting for the conversation\", \
             open;dur=300;desc=\"starting Claude Code\", \
             start;dur=1000;desc=\"Claude Code beginning the turn\", \
             ttft;dur=2000;desc=\"first token\", \
             gen;dur=4000;desc=\"the rest of the answer\", \
             total;dur=7360"
        );
    }

    #[test]
    fn a_conversation_handed_to_a_ready_process_says_so() {
        let t0 = Instant::now();
        let c = Clock::starting_at(t0);
        c.opened(Duration::from_millis(30), true);
        c.begun(at(t0, 35));
        assert_eq!(
            c.stream_header().unwrap().to_str().unwrap(),
            "mc;dur=5;desc=\"Mother Claude\", open;dur=30;desc=\"a ready Claude Code\""
        );
    }

    #[test]
    fn a_stream_and_a_conversation_already_open_leave_out_what_did_not_happen() {
        let t0 = Instant::now();
        let c = Clock::starting_at(t0);
        assert!(
            c.header().is_none(),
            "nothing before the turn is handed over"
        );
        c.ready(at(t0, 5)); // before the turn: not this request's
        c.begun(at(t0, 10));
        c.first(at(t0, 900));
        c.ended(at(t0, 2_000));
        assert_eq!(
            c.stream_header().unwrap().to_str().unwrap(),
            "mc;dur=10;desc=\"Mother Claude\", ttft;dur=890;desc=\"first token\""
        );
        assert!(c
            .header()
            .unwrap()
            .to_str()
            .unwrap()
            .ends_with("gen;dur=1100;desc=\"the rest of the answer\", total;dur=2000"));
    }
}
