//! Keeping the Claude API's conversations in bounds: a conversation idle
//! for [`IDLE_CLOSE`] has its Claude Code process closed (its next request
//! resumes it from its transcript) — or for the time [`IDLE_ENV`] gives its
//! client folder — tool calls a client has not answered for [`TOOL_WAIT`]
//! are given up (the turn ends; results sent later are read as a message),
//! and processes kept ready whose settings nobody asks for any more are let
//! go ([`super::spares`]).

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::state::AppState;

/// An idle conversation's process is closed after this.
pub const IDLE_CLOSE: Duration = Duration::from_secs(10 * 60);
/// The variable giving client folders a time of their own
/// (`xiangqi-solver=30m`, several separated by commas).
pub const IDLE_ENV: &str = "MOTHER_CLAUDE_API_IDLE_CLOSE";
/// The shortest and the longest time a client folder may have.
const IDLE_MIN: Duration = Duration::from_secs(60);
const IDLE_MAX: Duration = Duration::from_secs(24 * 60 * 60);
/// Tool calls nobody answers are given up after this.
pub const TOOL_WAIT: Duration = Duration::from_secs(30 * 60);
/// How often it looks.
const EVERY: Duration = Duration::from_secs(30);

/// Starts the sweeper, once (the first Claude API request does).
pub fn ensure(state: &AppState) {
    if state.bridge.api.sweeping.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(EVERY).await;
            sweep(&state, Instant::now()).await;
        }
    });
}

/// The client folders' own times [`IDLE_ENV`] gives: `folder=time`, the
/// time in seconds (`90s`), minutes (`30m`, or a bare number) or hours
/// (`2h`), from a minute to a day. An entry that does not read so is left
/// out.
pub fn idle_rules_from(raw: Option<&str>) -> Vec<(String, Duration)> {
    let mut out: Vec<(String, Duration)> = Vec::new();
    for entry in raw
        .unwrap_or_default()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|e| !e.is_empty())
    {
        let parsed = entry.split_once('=').and_then(|(folder, time)| {
            let folders = super::spares::folders_from(Some(folder));
            let time = duration_from(time)?;
            match folders.as_slice() {
                [one] if (IDLE_MIN..=IDLE_MAX).contains(&time) => Some((one.clone(), time)),
                _ => None,
            }
        });
        match parsed {
            Some((folder, time)) => {
                out.retain(|(f, _)| *f != folder);
                out.push((folder, time));
            }
            None => tracing::warn!(
                entry,
                "{IDLE_ENV}: not a client folder and a time from 1m to 24h; left out"
            ),
        }
    }
    out
}

fn duration_from(raw: &str) -> Option<Duration> {
    let raw = raw.trim();
    let (digits, unit) = match raw.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((at, _)) => raw.split_at(at),
        None => (raw, "m"),
    };
    let n: u64 = digits.parse().ok()?;
    let secs = match unit.trim() {
        "s" => n,
        "m" => n.checked_mul(60)?,
        "h" => n.checked_mul(60 * 60)?,
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

/// How long a conversation of client folder `client` stays open while idle:
/// the time of the deepest folder in `rules` it is in, else
/// [`IDLE_CLOSE`].
pub fn idle_close_for(rules: &[(String, Duration)], client: &str) -> Duration {
    rules
        .iter()
        .filter(|(folder, _)| super::spares::inside(client, folder))
        .max_by_key(|(folder, _)| folder.len())
        .map_or(IDLE_CLOSE, |(_, time)| *time)
}

/// One look: what is idle past its time is closed.
pub async fn sweep(state: &AppState, now: Instant) {
    let store = &state.bridge.api;
    let rules = store.idle_rules();
    let mut ids = store.idle_open_by(now, |client| idle_close_for(&rules, client));
    ids.extend(store.stale_waiting(now.checked_sub(TOOL_WAIT).unwrap_or(now)));
    ids.sort();
    ids.dedup();
    for id in ids {
        tracing::debug!(conversation = %id, "closing an idle Claude API conversation");
        super::routes::close_conversation(state, &id).await;
    }
    store.spares.sweep(state, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_folders_get_a_time_of_their_own() {
        let rules = idle_rules_from(Some(
            "xiangqi-solver=30m, tools/bot=2h,quick=90s, plain=45 bad, x=0m, y=25h, =5m, z=5d",
        ));
        assert_eq!(
            rules,
            vec![
                ("xiangqi-solver".to_string(), Duration::from_secs(30 * 60)),
                ("tools/bot".to_string(), Duration::from_secs(2 * 60 * 60)),
                ("quick".to_string(), Duration::from_secs(90)),
                ("plain".to_string(), Duration::from_secs(45 * 60)),
            ]
        );
        assert!(idle_rules_from(None).is_empty());
        // The last entry for a folder wins.
        assert_eq!(
            idle_rules_from(Some("a=5m,a=20m")),
            vec![("a".to_string(), Duration::from_secs(20 * 60))]
        );

        let rules = idle_rules_from(Some("xiangqi-solver=30m,xiangqi-solver/lab=2m"));
        assert_eq!(
            idle_close_for(&rules, "xiangqi-solver/pc/2026-12-20"),
            Duration::from_secs(30 * 60)
        );
        assert_eq!(
            idle_close_for(&rules, "xiangqi-solver/lab/x"),
            Duration::from_secs(2 * 60),
            "the deepest folder"
        );
        assert_eq!(idle_close_for(&rules, "xiangqi-solver-dev/pc"), IDLE_CLOSE);
        assert_eq!(idle_close_for(&[], "anything"), IDLE_CLOSE);
    }
}
