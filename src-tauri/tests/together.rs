//! Claude, ChatGPT and the user's computers as one (docs/PLAN-TOGETHER.md):
//! several Mother Claudes in one process, paired as people pair them
//! (`support/two.rs`). No test starts the real Claude Code or Codex.

#[cfg(unix)]
#[path = "together/chatgpt.rs"]
mod chatgpt;
#[cfg(unix)]
#[path = "support/codex.rs"]
mod codex;
#[cfg(unix)]
#[path = "together/fallback.rs"]
mod fallback;
#[path = "support/kept.rs"]
mod kept;
#[path = "together/resources.rs"]
mod resources;
#[cfg(unix)]
#[path = "together/spread.rs"]
mod spread;
#[cfg(unix)]
#[path = "together/teams.rs"]
mod teams;
#[path = "support/two.rs"]
mod two;
