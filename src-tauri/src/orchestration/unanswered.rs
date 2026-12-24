//! A question nobody answers (docs/TEAMS.md "A question nobody answers"):
//! what a role that runs without permission prompts is asked about all the
//! same.
//!
//! Claude Code asks its user about some calls whatever the permission mode:
//! its own safety checks, such as `rm -rf` on a path from a variable. No
//! saved permission answers those, and the user of such a role chose not to
//! be asked — they may be asleep. Its card would hold the role, and with it
//! whoever waits for its work. So once it waited the time they set
//! (`scheduler.json` `unansweredMinutes`: 10; 0: it waits as any card does)
//! it is answered with a no that says why, and the role goes on another way.
//!
//! Only a tool's permission, and only while the role runs without prompts:
//! a question, a plan, what Mother Claude itself asks about, and every card
//! of a role whose user chose to be asked wait as they always did.

use std::time::Duration;

use serde_json::json;

use crate::claude::model::{NoticeLevel, PendingItem, PendingKind};
use crate::claude::owned::is_dangerous_mode;
use crate::state::AppState;

/// The characters of Claude Code's own reason a role is told.
const REASON_MAX: usize = 400;

/// How long a role's card waits for an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patience {
    pub wait: Duration,
    minutes: u32,
    team: String,
    role: String,
    title: String,
}

/// How long `item`'s card waits, when it is one of a role that runs without
/// permission prompts — of a team here, or of one of a paired computer that
/// this one runs. `None`: as long as any card.
pub fn patience(state: &AppState, item: &PendingItem) -> Option<Patience> {
    let minutes = state.scheduler.limits().unanswered_minutes;
    if minutes == 0 || item.kind != PendingKind::Permission {
        return None;
    }
    let (team, role, title) = role_of(state, &item.session_id)?;
    // The mode it runs in now: one whose prompts were switched on again has a
    // user who wants to be asked.
    let mode = state.control.state(&item.session_id)?.permission_mode;
    if !is_dangerous_mode(mode.as_deref()) {
        return None;
    }
    Some(Patience {
        wait: state.teams.unanswered_wait(minutes),
        minutes,
        team,
        role,
        title,
    })
}

/// The team, the role and its title of a role session of this computer.
fn role_of(state: &AppState, session: &str) -> Option<(String, String, String)> {
    if let Some((team, role)) = state.teams.owned_role(session) {
        let title = team
            .role(&role)
            .map_or_else(|| role.clone(), |r| r.title.clone());
        return Some((team.id, role, title));
    }
    let hosted = state.machines.work.roles.of_session(session)?.record();
    Some((hosted.team, hosted.role, hosted.role_title))
}

impl Patience {
    /// Nobody answered `item`: audited, and told to the desktop. What the
    /// role is told; `reason`: Claude Code's own for asking.
    pub fn gave_up(&self, state: &AppState, item: &PendingItem, reason: Option<&str>) -> String {
        let tool = item.tool_name.as_deref().unwrap_or("a tool");
        let audit = &state.devices.audit;
        audit.record(crate::server::devices::audit::AuditEntry {
            action: "team.unanswered".into(),
            principal: Some("host".into()),
            detail: Some(json!({
                "session": item.session_id,
                "team": self.team,
                "role": self.role,
                "tool": tool,
                "minutes": self.minutes,
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
        crate::server::ws::publish_notice(
            state,
            NoticeLevel::Warning,
            format!(
                "Nobody answered the {} role's question about {tool} in {}: it was told no, and \
                 goes on without it.",
                self.title,
                minutes_label(self.minutes)
            ),
            Some(&item.session_id),
        );
        said(self.minutes, reason)
    }
}

/// `text` without a terminal's escape sequences: Claude Code may colour its
/// reason.
fn without_colours(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        // `ESC [ … letter`: gone up to that letter.
        if chars.as_str().starts_with('[') {
            chars.next();
            chars.by_ref().find(|c| c.is_ascii_alphabetic());
        }
    }
    out
}

fn minutes_label(minutes: u32) -> String {
    match minutes {
        1 => "a minute".into(),
        n => format!("{n} minutes"),
    }
}

/// What a role hears when nobody answered: that nothing ran, why Claude Code
/// asked, and how to go on — never around the check.
fn said(minutes: u32, reason: Option<&str>) -> String {
    let why = reason
        .map(|r| super::board::clean(&without_colours(r), REASON_MAX))
        .filter(|r| !r.is_empty())
        .map(|r| format!(" Its reason: «{r}»"))
        .unwrap_or_default();
    format!(
        "Nobody answered in {}, so this did not run and nothing changed. Claude Code asks your \
         user about it even where permission prompts are off.{why} Go on without waiting for \
         them: do it the way that reason names when it names one (such as a path written out in \
         place of a variable), or leave it and say so in your report. Never work around the \
         check.",
        minutes_label(minutes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_hears_why_it_was_asked_and_how_to_go_on() {
        let reason = "Dangerous rm operation on possibly-empty variable path: ${S}. Pass a \
                      literal path, or guard the value with ${NAME:?}.";
        let text = said(10, Some(reason));
        assert!(
            text.starts_with("Nobody answered in 10 minutes, so this did not run"),
            "{text}"
        );
        assert!(text.contains(&format!("«{reason}»")), "{text}");
        assert!(text.contains("Never work around the check"), "{text}");
        // One without a reason says none.
        let bare = said(1, Some("  "));
        assert!(bare.starts_with("Nobody answered in a minute,"), "{bare}");
        assert!(!bare.contains("Its reason"), "{bare}");
        // A long one is cut, and a terminal's colours are left out.
        let long = said(
            5,
            Some(&format!("\u{1b}[31m{}\u{1b}[0m", "x".repeat(2_000))),
        );
        assert!(
            long.chars().count() < 2 * REASON_MAX + 400,
            "{}",
            long.len()
        );
        assert!(!long.contains("[31m") && !long.contains("[0m"), "{long}");
    }
}
