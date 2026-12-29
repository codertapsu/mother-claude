//! A role's session that has stopped, and somebody goes on with it outside of
//! its team: on its own page (a message, *Continue*), with another session's
//! `session_send` or `session_ask`, a scheduled prompt, a pause that ends. It
//! goes on as that role: its team's launcher starts it, with the role's
//! permission mode, the team's tools, its charter and the guard, and what
//! they wrote ends its first message. As a session like any other it would
//! have none of these.
//!
//! Only a role Claude runs on this computer, of a team that runs: a stopped
//! team's conversations are the user's to go on with as they like, one of
//! ChatGPT's takes a message whenever one comes, and a session another
//! process holds goes on there. A role this computer runs for another
//! computer's lead is that lead's to resume
//! (`machines::work::roles::host::wake_with`).

use std::time::Duration;

use super::super::templates::RoleDef;
use super::*;
use crate::claude::model::{Delivery, MessageReceipt};
use crate::server::error::{ApiError, ApiResult};

/// How long a role that is starting already is waited for.
const STARTING_WAIT: Duration = Duration::from_secs(60);
/// How often, and how far apart, the session list is looked at before a
/// session it shows as running counts as another process's.
const LOOKS: usize = 10;
const LOOK_AGAIN: Duration = Duration::from_millis(150);

/// The refusals of [`go_on`] that pass: the role waits for room (in the words
/// of its lead's computer, `role_waiting`), its team is paused, it is just
/// starting. What Mother Claude sends by itself (a scheduled prompt, a pause
/// that ends) is kept until then.
pub const LATER: [&str; 4] = ["role_waits", "role_waiting", "role_starting", "team_paused"];

/// What somebody wrote to a role's session that had stopped.
#[derive(Debug, Clone, Default)]
pub struct Said {
    pub text: String,
    pub images: Vec<ImageInput>,
    /// Whoever wrote it may write to a session without permission prompts
    /// ([`go_on`] says so): else no such session starts with it.
    pub(super) may_dangerous: bool,
}

impl Said {
    pub fn new(text: impl Into<String>, images: &[ImageInput]) -> Self {
        Self {
            text: text.into(),
            images: images.to_vec(),
            may_dangerous: false,
        }
    }

    /// Why `role` does not start with it.
    pub(super) fn refused(&self, role: &RoleDef) -> Option<String> {
        let unprompted = owned::is_dangerous_mode(Some(role.mode()));
        (unprompted && !self.may_dangerous).then(|| {
            format!(
                "The {} role runs without permission prompts: going on with it needs the \
                 dangerous right.",
                role.title
            )
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.images.is_empty()
    }

    /// The role's first message with it: last, and told apart from what
    /// Mother Claude has to say before it.
    pub(super) fn after(&self, opening: String) -> String {
        match (opening.trim().is_empty(), self.text.trim().is_empty()) {
            (_, true) => opening,
            (true, false) => self.text.clone(),
            (false, false) => format!(
                "{opening}\n\n[Mother Claude] Written to you here, while you were stopped:\n\n{}",
                self.text
            ),
        }
    }
}

/// The role of a team that runs whose session `session` is, when Claude runs
/// it here and Mother Claude started it.
fn role_of(state: &AppState, session: &str) -> Option<(Team, RoleDef)> {
    let (team, role) = state.teams.role_here(session)?;
    let role = team.role(&role).filter(|r| !r.is_chatgpt())?.clone();
    let starts = !team.stopped && !team.slot(&role.id).foreign;
    starts.then_some((team, role))
}

/// The role whose stopped session `session` is, with its team.
async fn stopped(state: &AppState, session: &str) -> Option<(Team, RoleDef)> {
    let (team, role) = role_of(state, session)?;
    // (One a switch or a restart holds is about to run again.)
    let held = state.control.switches.holding(session).is_some();
    if held || runner::is_up(state, session) {
        return None;
    }
    // One that stopped a moment ago may still be listed as running: looked at
    // again, until it is gone or another process holds it after all.
    for look in 0..LOOKS {
        if !owned::live_elsewhere(state, session).await {
            return Some((team, role));
        }
        if look + 1 < LOOKS {
            tokio::time::sleep(LOOK_AGAIN).await;
            crate::server::monitor::tick_once(state).await;
        }
    }
    None
}

/// Whether `caller` may go on with `role`, and its team lets it start.
fn allowed(team: &Team, role: &RoleDef, caller: Caller) -> ApiResult<()> {
    let right = Said {
        may_dangerous: caller.may_dangerous,
        ..Default::default()
    };
    if let Some(why) = right.refused(role) {
        return Err(ApiError::dangerous_blocked(why));
    }
    match halted(team) {
        Some(why) => Err(ApiError::conflict("team_paused", why).with("role", role.id.clone())),
        None => Ok(()),
    }
}

/// The task `session` holds, unless that is set aside until later: its role
/// goes on with that one. (What is next for it the loop hands out, by its own
/// rules.)
fn held_by(state: &AppState, team: &Team, session: &str) -> Option<Task> {
    state.teams.boards.read(&team.project, |b| {
        let held = b.held_by(session).filter(|t| t.aside().is_none());
        held.cloned()
    })
}

/// Why the role whose session `session` is could not go on for `caller` now:
/// asked while a process an earlier run of Mother Claude left still has it,
/// which is stopped only when nothing is in the way (`claude::takeover`).
/// Nothing is for a session that is no role's.
pub async fn check(state: &AppState, caller: Caller, session: &str) -> ApiResult<()> {
    let Some((team, role)) = role_of(state, session) else {
        return Ok(());
    };
    allowed(&team, &role, caller)?;
    if !state.mcp.enabled() {
        let off = StartError::Waiting(vec![TOOLS_OFF.to_string()]);
        return Err(refusal(&role, off));
    }
    let task = held_by(state, &team, session);
    let decision = choose(state, &team, &role, task.as_ref());
    let req = request(&team, &role, &decision, task.as_ref());
    // (The place that process has becomes the role's.)
    let mut running = running_workers(state).await;
    running.retain(|w| w.session_id != session);
    match capacity::consider(state, &req, &running).admission {
        Admission::Admit => Ok(()),
        Admission::Wait { reasons } => Err(refusal(&role, StartError::Waiting(reasons))),
    }
}

/// Why a role did not start, for who wrote to it.
fn refusal(role: &RoleDef, e: StartError) -> ApiError {
    let failed = match e {
        StartError::Waiting(reasons) => {
            let why = reasons.join("; ");
            let why = why.trim_end_matches('.');
            let why = format!("The {} role can't start now: {why}.", role.title);
            let hint = "In its team's thread a message waits until it does.";
            ApiError::conflict("role_waits", format!("{why} {hint}")).with("why", why)
        }
        StartError::Failed(m) => ApiError::unprocessable("role_not_started", m),
        e => ApiError::conflict("role_not_started", e.to_string()),
    };
    failed.with("role", role.id.clone())
}

/// `session` goes on with what `caller` wrote (`said`, or nothing), when it is
/// the stopped session of a role ([`stopped`]): the session it goes on as — a
/// new one when its conversation is gone. `None`: it is none, or it runs by
/// now, and `said` was not asked for.
pub async fn go_on(
    state: &AppState,
    caller: Caller,
    session: &str,
    said: impl FnOnce() -> Said,
) -> ApiResult<Option<String>> {
    let mut said = Some(said);
    let mut written: Option<Said> = None;
    let until = tokio::time::Instant::now() + STARTING_WAIT;
    loop {
        let Some((team, role)) = stopped(state, session).await else {
            return Ok(None);
        };
        allowed(&team, &role, caller)?;
        // The loop may be starting it right now: what was written goes to it
        // then as any message does.
        let starting = || state.teams.runtime(&team.id, &role.id).starting;
        if starting() {
            if tokio::time::Instant::now() > until {
                let why = format!(
                    "The {} role is starting. Try again in a moment.",
                    role.title
                );
                let e = ApiError::conflict("role_starting", why);
                return Err(e.with("role", role.id.clone()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        }
        if let Some(said) = said.take() {
            written = Some(ready(state, caller, session, said())?);
        }
        let start = start_with(
            state.clone(),
            team.clone(),
            role.clone(),
            session.to_string(),
            written.clone().unwrap_or_default(),
        );
        let down = || Err(StartError::Failed("Mother Claude is shutting down.".into()));
        match to_the_end(start).await.unwrap_or_else(down) {
            Ok(id) => return Ok(Some(id)),
            // (The loop was quicker.)
            Err(StartError::Refused(_)) if starting() => {}
            Err(e) => return Err(refusal(&role, e)),
        }
    }
}

/// `said` by `caller` as it goes to a role that had stopped. As with any
/// session that goes on (`owned::continue_as`), a message says what a pause
/// stopped and brings what it held.
fn ready(state: &AppState, caller: Caller, session: &str, mut said: Said) -> ApiResult<Said> {
    said.may_dangerous = caller.may_dangerous;
    said.images = owned::validate_images(&said.images)?;
    let note = (!said.is_empty()).then(|| usage_guard::went_on(state, session));
    if let Some(note) = note.flatten() {
        said.text = format!("{note}\n\n{}", said.text);
    }
    if said.text.len() > owned::MAX_TEXT_BYTES {
        return Err(ApiError::unprocessable(
            "message_too_long",
            "The message is too long.",
        ));
    }
    Ok(said)
}

/// Starts `role` with what was written to its stopped `session`. The pauses
/// that hold it let go of it only once that is in: run to the end, whoever
/// wrote it may be gone by then.
async fn start_with(
    state: AppState,
    team: Team,
    role: RoleDef,
    session: String,
    said: Said,
) -> Result<String, StartError> {
    let message = !said.is_empty();
    let mark = message
        .then(|| usage_guard::mark_message(&state, &session))
        .flatten();
    let running = running_workers(&state).await;
    let task = held_by(&state, &team, &session).map(|t| t.id);
    let started = start_as(
        &state,
        &team.id,
        &role.id,
        task,
        &running,
        false,
        Some(said),
    );
    match started.await {
        Ok(id) => {
            usage_guard::note_started(&state, &id, message);
            if message {
                usage_guard::note_message(&state, &session).await;
            }
            Ok(id)
        }
        Err(e) => {
            usage_guard::unmark_message(&state, &session, mark);
            Err(e)
        }
    }
}

/// A message to `session`, when it is the stopped session of a role: the role
/// goes on with it ([`go_on`]). `None`: it goes to it as any message does.
pub async fn wake_with(
    state: &AppState,
    may_dangerous: bool,
    session: &str,
    said: impl FnOnce() -> Said,
) -> ApiResult<Option<MessageReceipt>> {
    // (Whoever writes; the role starts with its team's starter's rights.)
    let caller = Caller {
        may_dangerous,
        desktop: false,
    };
    let went = go_on(state, caller, session, said).await?;
    Ok(went.map(|id| MessageReceipt {
        delivery: Delivery::Sent,
        message_id: uuid::Uuid::new_v4().to_string(),
        after: None,
        session: Some(id),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_ends_the_first_message() {
        let said = |text: &str| Said::new(text, &[]);
        let after = |text: &str, opening: &str| said(text).after(opening.into());
        assert_eq!(after("Which tickets?", ""), "Which tickets?");
        assert_eq!(after("", "Your task."), "Your task.");
        let both = after("Which tickets?", "Your task.");
        assert!(both.starts_with("Your task.\n\n[Mother Claude] Written to you here"));
        assert!(both.ends_with(":\n\nWhich tickets?"), "{both}");
        assert!(said(" \n").is_empty() && !said("x").is_empty());
    }

    /// Also when the role's mode changed after whoever wrote was let through.
    #[test]
    fn an_unprompted_role_starts_with_nothing_from_who_may_not_write_to_it() {
        let role = |mode: &str| RoleDef {
            title: "Lead".into(),
            permission_mode: Some(mode.into()),
            ..Default::default()
        };
        let mut said = Said::new("Delete it all.", &[]);
        for mode in ["default", "acceptEdits", "plan", "auto"] {
            assert_eq!(said.refused(&role(mode)), None, "{mode}");
        }
        for mode in ["bypassPermissions", "dontAsk"] {
            let why = said.refused(&role(mode)).expect(mode);
            assert!(why.starts_with("The Lead role runs without permission prompts"));
        }
        said.may_dangerous = true;
        assert_eq!(said.refused(&role("bypassPermissions")), None);
    }
}
