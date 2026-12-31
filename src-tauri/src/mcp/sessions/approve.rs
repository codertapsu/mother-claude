//! Who agrees to one session talking to another: a permission the user saved
//! ("talking to other sessions", `pending::rules`), else a card on the
//! calling session (`PendingSource::Session`) — and the audit line each
//! read, send, ask and start leaves.
//!
//! A card offers to remember the answer for this session, its project or
//! every session here, and — when it talks to a session on this computer —
//! for *these two sessions*, both ways. A card that is dangerous because the
//! session it talks to runs without permission prompts can be remembered
//! too, by someone with the dangerous right: the permission then says it
//! covers such sessions (`ungated`), and only such a permission covers
//! them; the delivery it allows carries that right, as an approval does.
//!
//! **Between Claude and ChatGPT** ([`Card::crosses`]) words leave for the
//! other one's company: what a Claude session said or is called for OpenAI,
//! what a ChatGPT conversation said for Anthropic. The card says so, and only
//! a permission saved from such a card, or in Settings, covers it
//! (`crossing`). That is also why a ChatGPT conversation asks before it sees
//! which sessions there are, which a Claude session does not.

use serde_json::{json, Value};

use super::format::noun;
use super::target::{Me, Target};
use super::APPROVAL_TIMEOUT;
use crate::claude::model::{
    Assistant, GrantOffer, PendingItem, PendingKind, PendingSource, ResolvedBy, RuleKind, TalkWith,
};
use crate::mcp::ToolError;
use crate::pending::{self, rules, WaitEnd};
use crate::server::devices::audit::AuditEntry;
use crate::state::AppState;

/// What the calling session asks to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// See which sessions there are (asked for a ChatGPT conversation).
    List,
    Read,
    Send,
    Ask,
    Start,
    /// Have ChatGPT make a picture (`image_create`).
    Picture,
}

impl Action {
    /// The tool, as the card names it (`tool_name`).
    pub(crate) fn tool(self) -> &'static str {
        match self {
            Action::List => "session_list",
            Action::Read => "session_read",
            Action::Send => "session_send",
            Action::Ask => "session_ask",
            Action::Start => "session_start",
            Action::Picture => "image_create",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Action::List => "list",
            Action::Read => "read",
            Action::Send => "send",
            Action::Ask => "ask",
            Action::Start => "start",
            Action::Picture => "picture",
        }
    }
}

/// What a card shows.
pub(crate) struct Card<'a> {
    pub action: Action,
    pub me: &'a Me,
    /// The session it reads, messages or asks (`None`: a start, the list).
    pub target: Option<&'a Target>,
    /// Whose session that is, or the started one (absent: Claude's).
    pub to: Option<Assistant>,
    /// Where: this computer's name or the paired computer's.
    pub computer: String,
    /// The paired computer's id (`None`: here).
    pub machine: Option<String>,
    /// The target's folder, or the one a start runs in.
    pub folder: Option<String>,
    /// The target's project, or the started one's.
    pub project_name: Option<String>,
    /// The message, question or first prompt (as the caller wrote it).
    pub message: Option<&'a str>,
    /// `session_read`: how many messages.
    pub last: Option<usize>,
    /// … with what its tools did and returned.
    pub tools: bool,
    /// Why it is dangerous (the target runs without permission prompts).
    pub dangerous: Option<String>,
    /// The calling session runs without permission prompts: what the other
    /// session would say back to it is dangerous too (*these two sessions*
    /// covers both ways).
    pub caller_unprompted: bool,
    /// A question whose answer comes by itself: the session does not wait for it.
    pub later: bool,
}

impl<'a> Card<'a> {
    /// A ChatGPT conversation asks which sessions there are.
    pub(crate) fn list(me: &'a Me) -> Self {
        Self {
            action: Action::List,
            me,
            target: None,
            to: None,
            computer: me.computer.clone(),
            machine: None,
            folder: None,
            project_name: None,
            message: None,
            last: None,
            tools: false,
            dangerous: None,
            caller_unprompted: false,
            later: false,
        }
    }

    /// Between Claude and ChatGPT: words leave for the other one's company.
    pub(crate) fn crosses(&self) -> bool {
        self.me.assistant != self.to
    }

    /// Which words go to whom, for a card between the two.
    fn leaves(&self) -> Option<&'static str> {
        if !self.crosses() {
            return None;
        }
        let from_chatgpt = self.me.assistant.is_some();
        Some(match (self.action, from_chatgpt) {
            (Action::List, _) => "Their names go to ChatGPT (OpenAI).",
            // The person's own messages too, not only the assistant's.
            (Action::Read, true) => "What was said there goes to ChatGPT (OpenAI).",
            (Action::Read, false) => "What was said there goes to Claude (Anthropic).",
            (Action::Ask | Action::Start, true) => {
                "What Claude says there goes to ChatGPT (OpenAI)."
            }
            (Action::Send, true) => "What ChatGPT says goes to Claude (Anthropic).",
            (Action::Picture, _) | (_, false) => "It goes to ChatGPT (OpenAI).",
        })
    }
}

/// Who agreed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Allowed {
    /// A person's name, or the permission that covered it.
    pub by: Option<String>,
    /// The covering permission's id.
    pub rule: Option<String>,
    /// A dangerous card was allowed (someone with the dangerous right).
    pub dangerous: bool,
}

pub(crate) fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    }
}

/// The card's title (the server's words; the dashboard words its own).
pub(crate) fn title(c: &Card) -> String {
    let on = if c.machine.is_some() {
        format!(" on {}", c.computer)
    } else {
        String::new()
    };
    let name = c.target.map(|t| clip(&t.name, 60)).unwrap_or_default();
    let who = noun(c.to);
    match c.action {
        Action::Picture => format!("Make a picture with ChatGPT{on}"),
        Action::List => "See which sessions you have".to_string(),
        Action::Read => format!("Read the {who} “{name}”{on}"),
        Action::Send => format!("Message the {who} “{name}”{on}"),
        Action::Ask => format!("Ask the {who} “{name}”{on}"),
        Action::Start => format!(
            "Start a {who} in {}{on}",
            c.project_name
                .as_deref()
                .filter(|p| !p.is_empty())
                .map(|p| clip(p, 60))
                .unwrap_or_else(|| "a project".into())
        ),
    }
}

/// One line under the title.
fn detail(c: &Card) -> String {
    let from = clip(&c.me.name, 60);
    let said = c.message.map(|m| clip(m, 160)).unwrap_or_default();
    let what = match c.action {
        Action::List => format!(
            "“{from}” wants to see your sessions: their names, projects and computers, and \
             whether they run."
        ),
        Action::Read => format!(
            "“{from}” wants to read its last {} messages{}.",
            c.last.unwrap_or(super::READ_DEFAULT),
            if c.tools {
                ", with what its tools did and returned"
            } else {
                ""
            }
        ),
        Action::Send => format!("“{from}” sends: {said}"),
        Action::Picture => format!("“{from}” asks for: {said}"),
        Action::Ask if c.later => format!("“{from}” asks, and gets the answer later: {said}"),
        Action::Ask => format!("“{from}” asks, and waits for the answer: {said}"),
        Action::Start => format!(
            "“{from}” starts it in {} with: {said}",
            c.folder
                .as_deref()
                .unwrap_or("its folder for conversations about no project")
        ),
    };
    match c.leaves() {
        // First: a long message is cut on a phone's notice.
        Some(leaves) => format!("{leaves} {what}"),
        None => what,
    }
}

/// The card itself.
pub(crate) fn item(c: &Card) -> PendingItem {
    let t = c.target;
    let input = json!({
        "action": c.action.key(),
        "session": t.map(|t| t.id.clone()),
        "sessionName": t.map(|t| t.name.clone()),
        "sessionProject": c.project_name,
        "assistant": c.to,
        "fromAssistant": c.me.assistant,
        "folder": c.folder,
        "computer": c.computer,
        "machine": c.machine,
        "here": c.machine.is_none(),
        "live": t.map(|t| t.live),
        "status": t.map(|t| t.status.clone()),
        "permissionMode": t.and_then(|t| t.permission_mode.clone()),
        "message": c.message,
        "last": c.last,
        "tools": c.tools.then_some(true),
        "later": c.later.then_some(true),
        "from": c.me.name,
        "fromSession": c.me.session,
        "project": c.me.project,
        "projectName": c.me.project_name,
    });
    let input = strip_nulls(input);
    PendingItem {
        session_id: c.me.session.clone(),
        kind: PendingKind::Permission,
        source: PendingSource::Session,
        tool_name: Some(c.action.tool().into()),
        title: title(c),
        detail: Some(detail(c)),
        input: Some(input),
        dangerous: c.dangerous.is_some(),
        dangerous_reason: c.dangerous.clone(),
        grant: Some(GrantOffer {
            kind: RuleKind::Sessions,
            tool: None,
            patterns: None,
            suggested: Vec::new(),
            session: c.me.session.clone(),
            session_name: Some(c.me.name.clone()),
            project: c.me.project.clone(),
            project_name: c.me.project_name.clone(),
            machine: None,
            machine_name: None,
            blocked: None,
            ungated: c.dangerous.is_some(),
            crossing: c.crosses(),
            // These two, both ways: a session on this computer (the other
            // way round is asked here too).
            with: t
                .filter(|t| t.place.is_here() && t.id != c.me.session)
                .map(|t| TalkWith {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    ungated: c.dangerous.is_some() || c.caller_unprompted,
                }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// An object without its `null` members.
pub(crate) fn strip_nulls(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| !v.is_null()).collect()),
        other => other,
    }
}

/// The calling session is a role whose team was started with this session
/// among the ones it may ask (`orchestration::sources`): naming it was the
/// consent to read what it said and to ask it, whoever has it for now. What its
/// tools did and returned is more than that: a person allows it. In words, who
/// agreed.
pub(super) fn team_may_ask(state: &AppState, c: &Card<'_>) -> Option<String> {
    let t = c.target?;
    if !matches!(c.action, Action::Read | Action::Ask) || c.tools || state.rules.paused() {
        return None;
    }
    let (team, sources) = crate::orchestration::sources::of_role(state, &c.me.session)?;
    let is_it = |s: &&crate::orchestration::sources::Source| {
        t.ids().any(|id| s.session == id) && s.machine.as_deref() == t.place.machine()
    };
    let named = sources.iter().find(is_it)?;
    let may = c.dangerous.is_none() || named.ungated;
    may.then(|| format!("the start of the team on {team} (a session it may ask)"))
}

/// A permission covers it, or the start of its team, else a person allows it
/// on the card (or it is refused, unanswered or withdrawn).
pub(crate) async fn approve(state: &AppState, c: Card<'_>) -> Result<Allowed, ToolError> {
    let dangerous = c.dangerous.is_some();
    if let Some(by) = team_may_ask(state, &c) {
        return Ok(Allowed {
            by: Some(by),
            rule: None,
            dangerous,
        });
    }
    // A dangerous card (its target runs without permission prompts) is
    // covered only by a permission that says so, saved with the dangerous
    // right: the delivery then acts with that right.
    let covering = |subject: Option<&str>| {
        state.rules.covering(&rules::Ask {
            kind: RuleKind::Sessions,
            tool: None,
            session: &c.me.session,
            folder: c.me.project.as_deref(),
            project: c.me.project.as_deref(),
            machine: None,
            subject,
            unprompted: dangerous,
            crossing: c.crosses(),
            ..Default::default()
        })
    };
    let covered = match c.target {
        Some(t) => t.ids().find_map(|id| covering(Some(id))),
        None => covering(None),
    };
    if let Some(rule) = covered {
        return Ok(Allowed {
            by: Some(format!("your permission ({})", rules::describe(&rule))),
            rule: Some(rule.id),
            dangerous,
        });
    }
    let what = match c.action {
        Action::List => "seeing the list of sessions",
        Action::Read => "reading that session",
        Action::Send => "this message",
        Action::Ask => "this question",
        Action::Start => "starting that session",
        Action::Picture => "this picture",
    };
    Ok(Allowed {
        by: ask(state, item(&c), what).await?.and_then(|by| by.name),
        rule: None,
        dangerous,
    })
}

/// Raise a card and wait for a person: who allowed it, or which permission of
/// theirs. `what` it is about, for a refusal.
pub(crate) async fn ask(
    state: &AppState,
    card: PendingItem,
    what: &str,
) -> Result<Option<ResolvedBy>, ToolError> {
    let (guard, rx) = pending::raise(state, card).await;
    let id = guard.id().to_string();
    match pending::wait_end(rx, APPROVAL_TIMEOUT).await {
        WaitEnd::Decided(d) if d.is_allow() => Ok(state.pending.resolution(&id).and_then(|r| r.by)),
        WaitEnd::Decided(d) => {
            let note = d
                .message
                .filter(|m| !m.trim().is_empty())
                .map(|m| format!(" Their note: {}", clip(&m, 500)))
                .unwrap_or_default();
            Err(ToolError::new(
                "denied",
                format!(
                    "The user denied {what}. Don't retry it; ask the user what to do instead.{note}"
                ),
            ))
        }
        WaitEnd::TimedOut => {
            guard.expire();
            Err(ToolError::new(
                "approval_timeout",
                format!(
                    "Nobody approved {what} within {} minutes. Ask the user to approve it in \
                     Mother Claude, then try again.",
                    APPROVAL_TIMEOUT.as_secs() / 60
                ),
            ))
        }
        WaitEnd::Closed => Err(ToolError::new(
            "cancelled",
            "The approval was withdrawn. Try again if it is still needed.",
        )),
    }
}

/// The audit line: who, to whom, where, the text's SHA-256 (never the text).
pub(crate) fn audit(
    state: &AppState,
    action: &str,
    me: &Me,
    to: Option<&str>,
    machine: Option<&str>,
    text: Option<&str>,
    extra: Value,
) {
    let mut detail = json!({
        "from": me.session,
        "fromAssistant": me.assistant,
        "to": to,
        "textSha256": text.map(|t| crate::claude::secrets::sha256_hex(t.as_bytes())),
        "textBytes": text.map(str::len),
    });
    if let (Some(d), Value::Object(more)) = (detail.as_object_mut(), extra) {
        d.extend(more);
    }
    state.devices.audit.record(AuditEntry {
        action: action.to_string(),
        principal: Some("mcp".into()),
        device_id: machine.map(str::to_string),
        device_name: machine.map(|m| crate::machines::peer_name(state, m)),
        detail: Some(strip_nulls(detail)),
        ..AuditEntry::now()
    });
}
