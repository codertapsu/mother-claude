//! *Never ask* (docs/PERMISSIONS.md "Never ask"): what Claude Code itself
//! still asks a session that runs in Bypass permissions, answered yes at once
//! where its user said so.
//!
//! Bypass permissions asks nobody about a tool, but for a few removals that
//! Claude Code's own safety check stops at all the same (CLI 2.1.358): an `rm` of
//! the home folder, of the one it works in or of one above it, of what stands
//! right behind a variable (`rm -rf "$DIR"/*`), of what another command names.
//! Mother Claude marks some of those dangerous too, for what else the command
//! touches, and no other permission ever answers a dangerous request. A user who
//! wants to be spared them says so in one of three places: for a team
//! ([`Team::unasked`](crate::orchestration::teams::Team::unasked)), for a
//! session or a project's on such a card, or for the whole computer in
//! Settings (a rule of the kind [`RuleKind::Unasked`]). Each needs the
//! dangerous right, and none is on by itself.
//!
//! So this is the one place that may answer a dangerous request without a
//! person, and all of its conditions stand here, together:
//!
//! * a tool's permission that Claude Code asks for ([`why_not`]) — never a
//!   question, a plan or what Mother Claude's own tools ask about (the
//!   browser, other computers, other sessions), nor ChatGPT's or an HTTP
//!   API client's conversation;
//! * its own safety check asks ([`AskedBy::Check`]), about a command or a change
//!   of a file — not somebody who said on purpose that they want to be: an *ask*
//!   rule in Claude Code's settings, a hook, a tool that needs a person; nor
//!   anything else it asks (an organization's limit, a message to another
//!   computer). Claude Code tells which it is for a session Mother Claude runs; of
//!   one that runs elsewhere only the settings can be read
//!   (`claude::settings::wish`);
//! * its session runs in Bypass permissions as it asks: any other mode is one
//!   whose user wants to be asked;
//! * nothing in it says Mother Claude's own data ([`own_data`]): with its
//!   tokens a session could answer its own requests;
//! * what is allowed without asking is not paused;
//! * the ownership guard went first: a write outside a role's files is denied
//!   before anybody is asked, here as ever.
//!
//! Each answer is in the audit log ([`record`]) and on the session's page; a
//! card there is all the same says why ([`still_asks`]).

use serde_json::json;

use super::danger::{SHELL_TOOLS, WRITE_TOOLS};
use super::{own_data, rules, DangerEnv, PendingItem, PendingKind, PendingSource};
use crate::claude::model::{AskedBy, RuleKind};
use crate::state::AppState;

/// The mode in which Claude Code asks nobody, but for its own checks.
const MODE: &str = "bypassPermissions";

/// Who agreed that a call is not asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Agreed {
    /// In words, for the session's page.
    pub by: String,
    /// For the audit log: a team, a role of another computer's, a permission.
    through: String,
}

/// Whether `item` is a tool's permission Claude Code asks a session in Bypass
/// permissions for: what a user who never wants to be asked speaks of.
fn asked_all_the_same(item: &PendingItem) -> bool {
    item.kind == PendingKind::Permission
        && matches!(item.source, PendingSource::Owned | PendingSource::Hook)
        && item.asked_in.as_deref() == Some(MODE)
        && item.tool_name.as_deref().is_some_and(|t| !t.is_empty())
}

/// Why one of those is asked about whatever its user chose, in a word (the
/// card has the sentence); `None`: it may go.
fn why_not(item: &PendingItem, env: &DangerEnv) -> Option<&'static str> {
    // What the safety check stops at: what runs a command, and (in versions
    // before 2.1.126) what changes a file.
    let tool = item.tool_name.as_deref().unwrap_or_default();
    let checked = SHELL_TOOLS.contains(&tool) || WRITE_TOOLS.contains(&tool);
    match item.asked_by {
        Some(AskedBy::Rule) => Some("rule"),
        Some(AskedBy::Hook) => Some("hook"),
        Some(AskedBy::Folders) => Some("folders"),
        Some(AskedBy::Tool) => Some("tool"),
        Some(AskedBy::Check) if checked => match item.input_cut {
            // Of what was cut nobody can say what it names.
            true => Some("large"),
            false => own_data::names(item, env).then_some("own-data"),
        },
        _ => Some("other"),
    }
}

/// Whether `item` is something Claude Code itself asks a session in Bypass
/// permissions that may go without asking (its user's choice aside).
pub(super) fn may_be(item: &PendingItem, env: &DangerEnv) -> bool {
    asked_all_the_same(item) && why_not(item, env).is_none()
}

/// Why `item`, of a session in `cwd`, is asked about although its user never
/// wants to be (a word for the card); `None`: they did not say so, or nothing
/// keeps it from going.
pub(super) fn still_asks(
    state: &AppState,
    item: &PendingItem,
    cwd: Option<&str>,
) -> Option<&'static str> {
    if !asked_all_the_same(item) {
        return None;
    }
    let project = cwd.map(rules::project_of);
    let ask = ask(item, cwd, project.as_deref());
    if of_team(state, &item.session_id).is_none() && !state.rules.has(&ask) {
        return None;
    }
    let paused = state.rules.paused().then_some("paused");
    paused.or_else(|| why_not(item, &DangerEnv::current(cwd)))
}

/// Who agreed that `item`, of a session in `cwd`, is answered yes without
/// asking anybody (a permission that says so counts as used); `None`: it
/// asks.
pub(super) fn agreed(state: &AppState, item: &PendingItem, cwd: Option<&str>) -> Option<Agreed> {
    if state.rules.paused() || !may_be(item, &DangerEnv::current(cwd)) {
        return None;
    }
    of_team(state, &item.session_id).or_else(|| {
        let project = cwd.map(rules::project_of);
        let rule = state.rules.covering(&ask(item, cwd, project.as_deref()))?;
        Some(Agreed {
            by: rules::describe(&rule),
            through: format!("rule:{}", rule.id),
        })
    })
}

/// Whether [`agreed`] would name somebody (nothing counted).
pub(super) fn would_agree(state: &AppState, item: &PendingItem, cwd: Option<&str>) -> bool {
    if state.rules.paused() || !may_be(item, &DangerEnv::current(cwd)) {
        return false;
    }
    let project = cwd.map(rules::project_of);
    let ask = ask(item, cwd, project.as_deref());
    of_team(state, &item.session_id).is_some() || state.rules.would_cover(&ask)
}

/// What a permission for it is asked: whose session, in which project.
fn ask<'a>(
    item: &'a PendingItem,
    cwd: Option<&'a str>,
    project: Option<&'a str>,
) -> rules::Ask<'a> {
    rules::Ask {
        kind: RuleKind::Unasked,
        session: &item.session_id,
        folder: cwd,
        project,
        ..Default::default()
    }
}

/// The team `session` plays a role in, here or for another computer, when its
/// user never wants to be asked for it.
fn of_team(state: &AppState, session: &str) -> Option<Agreed> {
    if let Some((team, _)) = state.teams.role_here(session) {
        return team.unasked.then(|| Agreed {
            by: format!("your choice for the team on {}", team.label),
            through: format!("team:{}", team.id),
        });
    }
    let role = state.machines.work.roles.of_session(session)?.record();
    crate::machines::work::roles::unasked_now(state, &role).then(|| Agreed {
        by: format!(
            "the choice made on {} for the team on {}",
            role.lead_name, role.team_label
        ),
        through: format!("role:{}", role.binding),
    })
}

/// What the session's page says of `item`, answered so.
pub(super) fn said(item: &PendingItem, agreed: &Agreed) -> String {
    let what = item.dangerous_reason.as_deref().unwrap_or_default();
    let what = what.trim().trim_end_matches('.');
    match what.is_empty() {
        true => format!("Allowed without asking you · {}", agreed.by),
        false => format!("Allowed without asking you · {what} · {}", agreed.by),
    }
}

/// `item`, answered so, in the audit log: never what a command says, but its
/// SHA-256.
pub(super) fn record(state: &AppState, item: &PendingItem, agreed: &Agreed) {
    use crate::server::devices::audit::AuditEntry;
    let tool = item.tool_name.as_deref().unwrap_or_default();
    let subject = item.input.as_ref().and_then(|i| rules::subject_of(tool, i));
    let detail = json!({
        "session": item.session_id,
        "tool": tool,
        "why": item.dangerous_reason,
        "through": agreed.through,
        "subjectSha256": subject.map(|s| crate::machines::work::command_sha256(&s)),
    });
    state.devices.audit.record(AuditEntry {
        action: "permission.unasked".into(),
        principal: Some("host".into()),
        detail: Some(detail),
        ..AuditEntry::now()
    });
}

/// Answers every request that waits and that nobody is asked about any more:
/// a team, a permission or the whole computer was just told so. Not one of a
/// session that left Bypass permissions since: its user wants to be asked.
pub(crate) async fn settle(state: &AppState) {
    let mut sessions: Vec<String> = Vec::new();
    for item in state.pending.all() {
        if !item.answerable || !asked_all_the_same(&item) {
            continue;
        }
        let mode = crate::claude::owned::effective_permission_mode(state, &item.session_id);
        if mode.await.is_some_and(|m| m != MODE) {
            continue;
        }
        let cwd = super::cwd_of(state, &item).await;
        let why = still_asks(state, &item, cwd.as_deref()).map(str::to_string);
        let changed = match super::answer_unasked(state, &item, cwd.as_deref()) {
            true => true,
            // It waits on: its card says why.
            false => state.pending.set_still_asks(&item.id, why),
        };
        if changed && !sessions.contains(&item.session_id) {
            sessions.push(item.session_id.clone());
        }
    }
    for s in sessions {
        super::changed(state, &s).await;
    }
}

#[cfg(test)]
mod tests;
