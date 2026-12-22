//! Transcript summaries for the HTTP bridge (the v1 data model's last part).
//!
//! The dashboard builds its session list elsewhere: the roster from
//! `sessions/<pid>.json` (`claude/live.rs`), transcript aggregates from the
//! incremental index (`claude/index.rs`) and the summaries from
//! `claude/summaries.rs`. What remains here: [`stored_transcript_in`] (the
//! HTTP bridge resolves a stored conversation by id), [`summarize_transcript`]
//! (integration tests), the types they answer with, and [`now_ms`].

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::home::ClaudeHome;
use super::schema::{ContentBlock, MessageContent, TranscriptEvent};

/// Editor/CLI surface a session was started from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Surface {
    Cli,
    VsCode,
    JetBrains,
    Desktop,
    #[default]
    Unknown,
}

impl Surface {
    /// Map a transcript `entrypoint` value to a surface.
    pub fn from_entrypoint(entrypoint: &str) -> Self {
        let e = entrypoint.to_ascii_lowercase();
        if e == "cli" || e.contains("terminal") {
            Surface::Cli
        } else if e.contains("vscode") || e.contains("vs-code") {
            Surface::VsCode
        } else if e.contains("jetbrains") || e.contains("intellij") {
            Surface::JetBrains
        } else if e.contains("desktop") {
            Surface::Desktop
        } else {
            Surface::Unknown
        }
    }
}

/// One selectable option of a pending question.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

// Tolerant input: options arrive either as plain strings (legacy sidecar /
// simple askers) or as `{label, description}` objects (AskUserQuestion-shaped).
impl<'de> serde::Deserialize<'de> for QuestionOption {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Text(String),
            Full {
                label: String,
                #[serde(default)]
                description: Option<String>,
            },
        }
        Ok(match Repr::deserialize(deserializer)? {
            Repr::Text(label) => QuestionOption {
                label,
                description: None,
            },
            Repr::Full { label, description } => QuestionOption { label, description },
        })
    }
}

/// A pending question or permission prompt awaiting a human answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInput {
    pub kind: PendingKind,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub prompt: Option<String>,
    /// Very short topic chip (AskUserQuestion `header`), e.g. "Auth method".
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub header: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<QuestionOption>,
    /// Whether several options may be selected together.
    #[serde(default)]
    pub multi_select: bool,
    /// Salient context: the Bash command / file path for permissions, or the
    /// plan text for plan approval. Pre-summarized, display-ready.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub detail: Option<String>,
    /// Correlates an answer back to the blocked request (owned sessions).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub request_id: Option<String>,
    /// Whether this can actually be answered live (false for foreign sessions).
    #[serde(default)]
    pub answerable: bool,
    /// Whether answering would grant a dangerous permission (bypass, etc.).
    #[serde(default)]
    pub dangerous: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PendingKind {
    Permission,
    Question,
}

/// Aggregated token usage for a session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub total_tokens: u64,
}

/// A background task/agent/workflow a session launched, with its lifecycle
/// derived from the transcript (launch tool_use → async-launch result →
/// `task-notification` completion event).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTask {
    /// Task id as notifications reference it (b* bash, w* workflow, a* agent).
    pub id: String,
    /// "bash" | "agent" | "workflow".
    pub kind: String,
    /// Human label: the command description, agent description, or workflow name.
    pub label: String,
    /// "running" | "completed" | "failed" | "killed".
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub ended_at: Option<i64>,
}

/// Per-transcript summary derived from one `<id>.jsonl` file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSummary {
    pub id: String,
    pub cwd: Option<String>,
    pub surface: Surface,
    pub model: Option<String>,
    pub title: Option<String>,
    pub git_branch: Option<String>,
    pub started_at: Option<i64>,
    pub last_activity: Option<i64>,
    pub message_count: u64,
    pub usage: UsageSummary,
    /// A question / plan approval the transcript ends on, still unanswered —
    /// how foreign sessions' AskUserQuestion prompts become visible.
    pub pending: Option<PendingInput>,
    /// Background tasks the session launched (most recent last, capped).
    pub tasks: Vec<BackgroundTask>,
}

/// Parse an RFC3339 timestamp (e.g. `2026-06-23T08:59:08.494Z`) to epoch millis.
fn parse_ts_ms(ts: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

/// Current wall-clock time in epoch millis.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Summarize an already-parsed transcript into a [`TranscriptSummary`].
pub fn summarize_transcript(id: &str, events: &[TranscriptEvent]) -> TranscriptSummary {
    let mut summary = TranscriptSummary {
        id: id.to_string(),
        ..Default::default()
    };

    // Background-task launches awaiting their async-launch confirmation,
    // keyed by the launching tool_use id.
    let mut launches: HashMap<String, (String, String)> = HashMap::new();

    for ev in events {
        if let Some(ts) = ev.timestamp.as_deref().and_then(parse_ts_ms) {
            summary.started_at = Some(summary.started_at.map_or(ts, |s| s.min(ts)));
            summary.last_activity = Some(summary.last_activity.map_or(ts, |l| l.max(ts)));
        }
        // Subagent (sidechain) traffic shares the file but is not the main
        // conversation: it must not clear a pending main-chain question, nor
        // skew model/count. (Its timestamps above still count as activity.)
        if ev.is_sidechain == Some(true) {
            continue;
        }
        if let Some(cwd) = &ev.cwd {
            summary.cwd = Some(cwd.clone());
        }
        if let Some(branch) = &ev.git_branch {
            summary.git_branch = Some(branch.clone());
        }
        if let Some(entry) = ev.extra.get("entrypoint").and_then(|v| v.as_str()) {
            summary.surface = Surface::from_entrypoint(entry);
        }
        if ev.event_type == "ai-title" {
            if let Some(t) = ev.extra.get("aiTitle").and_then(|v| v.as_str()) {
                summary.title = Some(t.to_string());
            }
        }
        if ev.event_type == "user" || ev.event_type == "assistant" {
            summary.message_count += 1;
        }
        // A user event answers the open question only when it actually
        // addresses it: a tool_result for that question's tool_use id, or the
        // user typing a message. A parallel tool's result must not clear it —
        // and neither must an injected task-notification (not the user).
        if ev.event_type == "user" {
            if is_task_notification(ev) {
                apply_task_notification(ev, &mut summary.tasks);
            } else {
                record_task_launch_result(ev, &mut launches, &mut summary.tasks);
                if summary.pending.is_some()
                    && user_event_answers(
                        ev,
                        summary
                            .pending
                            .as_ref()
                            .and_then(|p| p.request_id.as_deref()),
                    )
                {
                    summary.pending = None;
                }
            }
        }
        if let Some(msg) = &ev.message {
            if ev.event_type == "assistant" {
                if let Some(model) = &msg.model {
                    summary.model = Some(model.clone());
                }
                if let Some(MessageContent::Blocks(blocks)) = &msg.content {
                    for block in blocks {
                        if block.block_type == "tool_use" {
                            if let Some(p) = pending_from_tool_use(block) {
                                summary.pending = Some(p);
                            }
                            if let (Some(id), Some(launch)) =
                                (&block.id, task_launch_from_tool_use(block))
                            {
                                launches.insert(id.clone(), launch);
                            }
                        }
                    }
                }
            }
            if let Some(usage) = &msg.usage {
                summary.usage.input_tokens += usage.input_tokens.unwrap_or(0);
                summary.usage.output_tokens += usage.output_tokens.unwrap_or(0);
                summary.usage.cache_read_tokens += usage.cache_read_input_tokens.unwrap_or(0);
                summary.usage.cache_creation_tokens +=
                    usage.cache_creation_input_tokens.unwrap_or(0);
            }
        }
    }
    summary.usage.total_tokens = summary.usage.input_tokens
        + summary.usage.output_tokens
        + summary.usage.cache_read_tokens
        + summary.usage.cache_creation_tokens;
    summary
}

/// How many background tasks to remember per session.
const TASKS_CAP: usize = 20;

/// True for the SDK-injected `task-notification` user events that report a
/// background task finishing.
fn is_task_notification(ev: &TranscriptEvent) -> bool {
    ev.extra
        .get("origin")
        .and_then(|o| o.get("kind"))
        .and_then(|k| k.as_str())
        == Some("task-notification")
}

/// Extract `<tag>…</tag>` from a notification's text (no regex needed).
fn tag_value<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim())
}

/// If this tool_use launches background work, describe it as (kind, label).
fn task_launch_from_tool_use(block: &ContentBlock) -> Option<(String, String)> {
    const LABEL_MAX: usize = 120;
    let name = block.name.as_deref()?;
    let input = block.input.as_ref();
    let field = |key: &str| {
        input
            .and_then(|i| i.get(key))
            .and_then(|v| v.as_str())
            .map(|v| truncate_chars(v, LABEL_MAX))
    };
    match name {
        "Bash" => {
            let background = input
                .and_then(|i| i.get("run_in_background"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            background.then(|| {
                (
                    "bash".to_string(),
                    field("description")
                        .or_else(|| field("command"))
                        .unwrap_or_else(|| "background command".into()),
                )
            })
        }
        "Agent" => Some((
            "agent".to_string(),
            field("description")
                .or_else(|| field("name"))
                .unwrap_or_else(|| "subagent".into()),
        )),
        "Workflow" => Some((
            "workflow".to_string(),
            field("name").unwrap_or_else(|| "workflow".into()),
        )),
        _ => None,
    }
}

/// A user event carrying the async-launch confirmation: its wrapper
/// `toolUseResult` holds the task id the later notification will reference.
fn record_task_launch_result(
    ev: &TranscriptEvent,
    launches: &mut HashMap<String, (String, String)>,
    tasks: &mut Vec<BackgroundTask>,
) {
    let Some(result) = ev.extra.get("toolUseResult").and_then(|v| v.as_object()) else {
        return;
    };
    // Only ASYNC launches become background tasks. Synchronous Agent runs also
    // carry an agentId in their result (status: "completed") — recording those
    // as "running" would pin a false badge forever, since no task-notification
    // will ever arrive for them.
    let is_async = result.get("status").and_then(|v| v.as_str()) == Some("async_launched")
        || result.get("isAsync").and_then(|v| v.as_bool()) == Some(true)
        || result.contains_key("backgroundTaskId");
    if !is_async {
        return;
    }
    // Which launch does this confirm? Match the tool_result block that belongs
    // to a pending launch (defensive against multi-result events).
    let tool_use_id = ev
        .message
        .as_ref()
        .and_then(|m| m.content.as_ref())
        .and_then(|c| match c {
            MessageContent::Blocks(blocks) => blocks
                .iter()
                .filter(|b| b.block_type == "tool_result")
                .find_map(|b| b.tool_use_id.clone().filter(|id| launches.contains_key(id))),
            MessageContent::Text(_) => None,
        });
    let Some(tool_use_id) = tool_use_id else {
        return;
    };
    let Some((kind, label)) = launches.remove(&tool_use_id) else {
        return;
    };
    let id = ["backgroundTaskId", "taskId", "agentId"]
        .iter()
        .find_map(|k| result.get(*k).and_then(|v| v.as_str()));
    let Some(id) = id else {
        return;
    };
    // Richer labels arrive with the confirmation (workflow name, description).
    let label = ["workflowName", "description"]
        .iter()
        .find_map(|k| result.get(*k).and_then(|v| v.as_str()))
        .map(|v| truncate_chars(v, 120))
        .unwrap_or(label);
    push_task(
        tasks,
        BackgroundTask {
            id: id.to_string(),
            kind,
            label,
            status: "running".into(),
            started_at: ev.timestamp.as_deref().and_then(parse_ts_ms),
            ended_at: None,
        },
    );
}

/// Apply a `task-notification` to the task list (or record an unseen task).
fn apply_task_notification(ev: &TranscriptEvent, tasks: &mut Vec<BackgroundTask>) {
    let Some(MessageContent::Text(content)) = ev.message.as_ref().and_then(|m| m.content.as_ref())
    else {
        return;
    };
    let (Some(id), Some(status)) = (tag_value(content, "task-id"), tag_value(content, "status"))
    else {
        return;
    };
    let ended_at = ev.timestamp.as_deref().and_then(parse_ts_ms);
    if let Some(task) = tasks.iter_mut().find(|t| t.id == id) {
        task.status = status.to_string();
        task.ended_at = ended_at;
        return;
    }
    // Completion for a launch outside what we saw (e.g. old transcript form).
    let kind = match id.chars().next() {
        Some('w') => "workflow",
        Some('a') => "agent",
        _ => "bash",
    };
    push_task(
        tasks,
        BackgroundTask {
            id: id.to_string(),
            kind: kind.into(),
            label: tag_value(content, "summary")
                .map(|v| truncate_chars(v, 120))
                .unwrap_or_default(),
            status: status.to_string(),
            started_at: None,
            ended_at,
        },
    );
}

fn push_task(tasks: &mut Vec<BackgroundTask>, task: BackgroundTask) {
    tasks.push(task);
    if tasks.len() > TASKS_CAP {
        let excess = tasks.len() - TASKS_CAP;
        tasks.drain(..excess);
    }
}

/// Whether a `user` event resolves the open transcript-derived prompt: it
/// carries a `tool_result` for the prompt's tool_use id (stored in
/// `request_id`), or the user typed actual text (the conversation moved on).
/// Without an id to correlate, any user event clears (conservative).
fn user_event_answers(ev: &TranscriptEvent, tool_use_id: Option<&str>) -> bool {
    let Some(tuid) = tool_use_id else {
        return true;
    };
    match ev.message.as_ref().and_then(|m| m.content.as_ref()) {
        Some(MessageContent::Text(t)) => !t.trim().is_empty(),
        Some(MessageContent::Blocks(blocks)) => blocks.iter().any(|b| {
            (b.block_type == "tool_result" && b.tool_use_id.as_deref() == Some(tuid))
                || (b.block_type == "text"
                    && b.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
        }),
        None => true,
    }
}

/// If this `tool_use` block is a question or plan approval the user must act
/// on, describe it as a [`PendingInput`] (not answerable — transcript-derived
/// prompts belong to sessions we don't own; `request_id` carries the tool_use
/// id so the answer can be correlated).
///
/// Recognized: the native `AskUserQuestion` (`{questions: [{question, header,
/// multiSelect, options: [{label, description}]}]}`), our sidecar's
/// `mcp__mother-claude__ask_user` (`{question, header?, options?,
/// multiSelect?}`), and `ExitPlanMode` (plan approval).
fn pending_from_tool_use(block: &ContentBlock) -> Option<PendingInput> {
    const DETAIL_MAX: usize = 2_000;
    let name = block.name.as_deref()?;
    let input = block.input.as_ref()?;

    if name == "ExitPlanMode" {
        let plan = input.get("plan").and_then(|v| v.as_str()).unwrap_or("");
        return Some(PendingInput {
            kind: PendingKind::Permission,
            tool: Some(name.to_string()),
            prompt: Some(
                "Claude finished planning and asks approval to start implementing.".into(),
            ),
            header: Some("Plan ready".into()),
            options: Vec::new(),
            multi_select: false,
            detail: (!plan.is_empty()).then(|| truncate_chars(plan, DETAIL_MAX)),
            request_id: block.id.clone(),
            answerable: false,
            dangerous: false,
        });
    }

    if name != "AskUserQuestion" && !name.ends_with("__ask_user") {
        return None;
    }
    // AskUserQuestion nests under `questions[]`; ask_user is the object itself.
    let all = input.get("questions").and_then(|v| v.as_array());
    let extra_questions = all.map(|a| a.len().saturating_sub(1)).unwrap_or(0);
    let q = all.and_then(|a| a.first()).unwrap_or(input);
    let mut prompt = q.get("question").and_then(|v| v.as_str())?.to_string();
    if extra_questions > 0 {
        prompt.push_str(&format!(
            " (+{extra_questions} more question{} in the session)",
            if extra_questions == 1 { "" } else { "s" }
        ));
    }
    let options = q
        .get("options")
        .and_then(|v| v.as_array())
        .map(|opts| {
            opts.iter()
                .filter_map(|o| {
                    if let Some(s) = o.as_str() {
                        return Some(QuestionOption {
                            label: s.to_string(),
                            description: None,
                        });
                    }
                    Some(QuestionOption {
                        label: o.get("label")?.as_str()?.to_string(),
                        description: o
                            .get("description")
                            .and_then(|d| d.as_str())
                            .map(String::from),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(PendingInput {
        kind: PendingKind::Question,
        tool: Some(name.to_string()),
        prompt: Some(prompt),
        header: q.get("header").and_then(|v| v.as_str()).map(String::from),
        options,
        multi_select: q
            .get("multiSelect")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        detail: None,
        request_id: block.id.clone(),
        answerable: false,
        dangerous: false,
    })
}

/// Truncate to at most `max` characters on a char boundary, appending `…`.
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}…")
}

/// The summary of one stored transcript, answered from the shared
/// transcript index (no second index, nothing re-read that the index already
/// holds), across every account's directory (a re-list, when one is needed,
/// covers all of them, so no account's sessions drop out). `None` when no
/// main transcript has that session id. Blocking.
pub fn stored_transcript_in(
    index: &super::index::TranscriptIndex,
    homes: &[(String, ClaudeHome)],
    id: &str,
) -> Option<TranscriptSummary> {
    if !super::ids::is_session_id(id) {
        return None;
    }
    if index.session_files(id).and_then(|f| f.main).is_none() {
        // Written since the last discovery pass? One stat per project dir
        // decides before paying for a full re-list.
        let name = format!("{id}.jsonl");
        let on_disk = homes.iter().any(|(_, home)| {
            std::fs::read_dir(home.projects_dir())
                .into_iter()
                .flatten()
                .flatten()
                .any(|d| d.path().join(&name).is_file())
        });
        if !on_disk {
            return None;
        }
        index.discover_homes(homes);
    }
    let files = index.session_files(id)?;
    files.main.as_ref()?;
    // Indexed now (a tail window when large; the rest in the background).
    index.ensure(id, true);
    index
        .with_main(id, |fi| summary_from_index(id, fi))
        .or_else(|| {
            Some(TranscriptSummary {
                id: id.to_string(),
                cwd: files
                    .project_dir
                    .as_ref()
                    .and_then(|d| d.file_name())
                    .and_then(|n| n.to_str())
                    .map(super::home::best_effort_decode),
                ..Default::default()
            })
        })
}

/// A legacy [`TranscriptSummary`] from the index aggregates of a file.
fn summary_from_index(id: &str, fi: &super::index::FileIndex) -> TranscriptSummary {
    let a = &fi.agg;
    let t = a.usage.total();
    TranscriptSummary {
        id: id.to_string(),
        cwd: fi.project_cwd_here(),
        surface: a
            .entrypoint
            .as_deref()
            .map(Surface::from_entrypoint)
            .unwrap_or_default(),
        model: a.display_model().map(str::to_string),
        title: a.custom_title.clone().or_else(|| a.ai_title.clone()),
        git_branch: a.git_branch.clone(),
        started_at: a.first_ts,
        last_activity: a.last_ts,
        message_count: t.messages + a.prompts,
        usage: UsageSummary {
            input_tokens: t.input,
            output_tokens: t.output,
            cache_read_tokens: t.cache_read,
            cache_creation_tokens: t.cache_write,
            total_tokens: t.input + t.output + t.cache_read + t.cache_write,
        },
        pending: None,
        tasks: a
            .tasks
            .iter()
            .map(|b| BackgroundTask {
                id: b.id.clone(),
                kind: b.kind.clone(),
                label: b.label.clone(),
                status: b.status.clone(),
                started_at: b.started_at,
                ended_at: b.ended_at,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::schema::parse_transcript;

    #[test]
    fn surface_mapping() {
        assert_eq!(Surface::from_entrypoint("cli"), Surface::Cli);
        assert_eq!(Surface::from_entrypoint("claude-vscode"), Surface::VsCode);
        assert_eq!(Surface::from_entrypoint("jetbrains"), Surface::JetBrains);
        assert_eq!(Surface::from_entrypoint("claude-desktop"), Surface::Desktop);
        assert_eq!(Surface::from_entrypoint("weird"), Surface::Unknown);
    }

    #[test]
    fn summarize_extracts_model_usage_title_and_activity() {
        let blob = r#"{"type":"user","timestamp":"2026-06-23T08:00:00.000Z","cwd":"/x/app","gitBranch":"main","entrypoint":"claude-vscode","message":{"role":"user","content":"hi"}}
{"type":"ai-title","aiTitle":"My Session"}
{"type":"assistant","timestamp":"2026-06-23T08:00:05.000Z","message":{"role":"assistant","model":"claude-opus","content":[{"type":"text","text":"yo"}],"usage":{"input_tokens":10,"output_tokens":4,"cache_read_input_tokens":100}}}"#;
        let events = parse_transcript(blob);
        let s = summarize_transcript("sess-1", &events);
        assert_eq!(s.model.as_deref(), Some("claude-opus"));
        assert_eq!(s.title.as_deref(), Some("My Session"));
        assert_eq!(s.cwd.as_deref(), Some("/x/app"));
        assert_eq!(s.git_branch.as_deref(), Some("main"));
        assert_eq!(s.surface, Surface::VsCode);
        assert_eq!(s.message_count, 2);
        assert_eq!(s.usage.input_tokens, 10);
        assert_eq!(s.usage.total_tokens, 114);
        assert_eq!(
            s.started_at,
            Some(parse_ts_ms("2026-06-23T08:00:00.000Z").unwrap())
        );
        assert_eq!(
            s.last_activity,
            Some(parse_ts_ms("2026-06-23T08:00:05.000Z").unwrap())
        );
    }

    #[test]
    fn background_task_lifecycle_from_transcript() {
        // launch (assistant tool_use) → async-launch result (user event with
        // toolUseResult) → completion notification (origin task-notification).
        let blob = r#"{"type":"assistant","timestamp":"2026-07-13T08:00:00.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"watch.sh","description":"Watch the CI run","run_in_background":true}}]}}
{"type":"user","timestamp":"2026-07-13T08:00:01.000Z","toolUseResult":{"stdout":"","backgroundTaskId":"bjrfky"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","content":"Command running in background with ID: bjrfky."}]}}
{"type":"assistant","timestamp":"2026-07-13T08:00:02.000Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu2","name":"Workflow","input":{"script":"export const meta = {}"}}]}}
{"type":"user","timestamp":"2026-07-13T08:00:03.000Z","toolUseResult":{"status":"async_launched","taskId":"wky2ru","workflowName":"review-changes"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu2","content":"Workflow launched. Task ID: wky2ru"}]}}
{"type":"user","timestamp":"2026-07-13T08:05:00.000Z","origin":{"kind":"task-notification"},"message":{"role":"user","content":"<task-notification>\n<task-id>bjrfky</task-id>\n<status>completed</status>\n<summary>Background command finished</summary>\n</task-notification>"}}"#;
        let s = summarize_transcript("t", &parse_transcript(blob));
        assert_eq!(s.tasks.len(), 2);
        let bash = s.tasks.iter().find(|t| t.id == "bjrfky").unwrap();
        assert_eq!(bash.kind, "bash");
        assert_eq!(bash.label, "Watch the CI run");
        assert_eq!(bash.status, "completed");
        assert!(bash.ended_at.is_some());
        let wf = s.tasks.iter().find(|t| t.id == "wky2ru").unwrap();
        assert_eq!(wf.kind, "workflow");
        assert_eq!(wf.label, "review-changes");
        assert_eq!(wf.status, "running");
        assert!(wf.ended_at.is_none());
    }

    #[test]
    fn notification_does_not_clear_pending_question_and_orphan_is_recorded() {
        let blob = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"q1","name":"AskUserQuestion","input":{"questions":[{"question":"Pick?","options":["a"]}]}}]}}
{"type":"user","origin":{"kind":"task-notification"},"timestamp":"2026-07-13T08:06:00.000Z","message":{"role":"user","content":"<task-notification>\n<task-id>a12345</task-id>\n<status>failed</status>\n<summary>Agent \"x\" failed</summary>\n</task-notification>"}}"#;
        let s = summarize_transcript("t", &parse_transcript(blob));
        assert!(
            s.pending.is_some(),
            "notification must not answer the question"
        );
        let orphan = s.tasks.iter().find(|t| t.id == "a12345").unwrap();
        assert_eq!(orphan.kind, "agent");
        assert_eq!(orphan.status, "failed");
    }

    #[test]
    fn synchronous_agent_run_is_not_a_background_task() {
        // Sync Agent results also carry an agentId — without async gating the
        // task would be pinned "running" forever (no notification ever comes).
        let blob = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu1","name":"Agent","input":{"description":"Explore code","prompt":"look around"}}]}}
{"type":"user","toolUseResult":{"status":"completed","agentId":"a9f0","content":"found it","usage":{}},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","content":"found it"}]}}"#;
        let s = summarize_transcript("t", &parse_transcript(blob));
        assert!(s.tasks.is_empty(), "sync agent must not be a task");

        // The async form (isAsync/async_launched) IS a task.
        let blob = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu2","name":"Agent","input":{"description":"Map sources"}}]}}
{"type":"user","timestamp":"2026-07-14T08:00:00.000Z","toolUseResult":{"status":"async_launched","isAsync":true,"agentId":"a2e5"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu2","content":"Async agent launched"}]}}"#;
        let s = summarize_transcript("t", &parse_transcript(blob));
        assert_eq!(s.tasks.len(), 1);
        assert_eq!(s.tasks[0].id, "a2e5");
        assert_eq!(s.tasks[0].status, "running");
    }

    #[test]
    fn foreground_bash_is_not_a_task() {
        let blob = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"ls"}}]}}
{"type":"user","toolUseResult":{"stdout":"ok"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","content":"ok"}]}}"#;
        let s = summarize_transcript("t", &parse_transcript(blob));
        assert!(s.tasks.is_empty());
    }

    #[test]
    fn trailing_ask_user_question_becomes_pending() {
        let blob = r#"{"type":"user","timestamp":"2026-06-23T08:00:00.000Z","message":{"role":"user","content":"hi"}}
{"type":"assistant","timestamp":"2026-06-23T08:00:05.000Z","message":{"role":"assistant","content":[{"type":"text","text":"Before I start:"},{"type":"tool_use","id":"tu1","name":"AskUserQuestion","input":{"questions":[{"question":"Which auth method?","header":"Auth","multiSelect":true,"options":[{"label":"OAuth","description":"Standards-based"},{"label":"API key"}]}]}}]}}"#;
        let s = summarize_transcript("q", &parse_transcript(blob));
        let p = s.pending.expect("question should be pending");
        assert_eq!(p.kind, PendingKind::Question);
        assert_eq!(p.prompt.as_deref(), Some("Which auth method?"));
        assert_eq!(p.header.as_deref(), Some("Auth"));
        assert!(p.multi_select);
        assert!(!p.answerable);
        assert_eq!(p.options.len(), 2);
        assert_eq!(p.options[0].label, "OAuth");
        assert_eq!(p.options[0].description.as_deref(), Some("Standards-based"));
        assert_eq!(p.options[1].description, None);
    }

    #[test]
    fn answered_question_clears_pending() {
        let blob = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"tu1","name":"AskUserQuestion","input":{"questions":[{"question":"Pick one","options":["a","b"]}]}}]}}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","content":"a"}]}}"#;
        let s = summarize_transcript("q", &parse_transcript(blob));
        assert!(s.pending.is_none());
    }

    #[test]
    fn sidecar_ask_user_and_plan_approval_detected() {
        let ask = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"mcp__mother-claude__ask_user","input":{"question":"Deploy now?","options":["Yes","No"]}}]}}"#;
        let s = summarize_transcript("q", &parse_transcript(ask));
        let p = s.pending.expect("ask_user should be pending");
        assert_eq!(p.kind, PendingKind::Question);
        assert_eq!(p.prompt.as_deref(), Some("Deploy now?"));
        assert_eq!(p.options.len(), 2);

        let plan = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"ExitPlanMode","input":{"plan":"1. Do X\n2. Do Y"}}]}}"#;
        let s = summarize_transcript("q", &parse_transcript(plan));
        let p = s.pending.expect("plan approval should be pending");
        assert_eq!(p.kind, PendingKind::Permission);
        assert_eq!(p.tool.as_deref(), Some("ExitPlanMode"));
        assert_eq!(p.detail.as_deref(), Some("1. Do X\n2. Do Y"));
    }

    #[test]
    fn question_options_accept_strings_and_objects() {
        let p: PendingInput = serde_json::from_value(serde_json::json!({
            "kind": "question",
            "prompt": "Pick",
            "options": ["plain", {"label": "rich", "description": "with text"}],
        }))
        .unwrap();
        assert_eq!(p.options[0].label, "plain");
        assert_eq!(p.options[1].label, "rich");
        assert_eq!(p.options[1].description.as_deref(), Some("with text"));
    }

    /// The Default account's directory alone.
    fn stored_transcript(
        index: &crate::claude::index::TranscriptIndex,
        home: &ClaudeHome,
        id: &str,
    ) -> Option<TranscriptSummary> {
        stored_transcript_in(
            index,
            &[(
                crate::claude::accounts::DEFAULT_ID.to_string(),
                home.clone(),
            )],
            id,
        )
    }

    #[test]
    fn stored_transcripts_come_from_the_shared_index() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(dir.path());
        let index = super::super::index::TranscriptIndex::new(None);
        let id = "5c0ffee0-1111-4222-8333-444455556666";
        let proj = home.transcript_dir("/Users/dev/scan");
        std::fs::create_dir_all(&proj).unwrap();
        // Not a session id, or no such transcript.
        assert!(stored_transcript(&index, &home, "scan-1").is_none());
        assert!(stored_transcript(&index, &home, id).is_none());
        // Written after the last discovery pass: still found.
        let path = proj.join(format!("{id}.jsonl"));
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"user","timestamp":"2026-06-23T08:00:00.000Z","cwd":"/Users/dev/scan","entrypoint":"claude-vscode","message":{"content":"hi"}}"#,
                "\n",
                r#"{"type":"custom-title","customTitle":"Scanned"}"#,
                "\n",
                r#"{"type":"user","cwd":"/Users/dev/elsewhere","message":{"content":"cd"}}"#,
                "\n",
            ),
        )
        .unwrap();
        let s = stored_transcript(&index, &home, id).unwrap();
        // Where the conversation lives, not where its shell drifted to.
        assert_eq!(s.cwd.as_deref(), Some("/Users/dev/scan"));
        assert_eq!(s.title.as_deref(), Some("Scanned"));
        assert_eq!(s.surface, Surface::VsCode);
        // Appends are picked up by the index's own update.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        writeln!(
            f,
            r#"{{"type":"assistant","timestamp":"2026-06-23T08:00:01.000Z","message":{{"id":"m1","model":"claude-opus-4-8","content":[{{"type":"text","text":"yo"}}],"usage":{{"input_tokens":3,"output_tokens":4}}}}}}"#
        )
        .unwrap();
        index.update(std::slice::from_ref(&path));
        let s = stored_transcript(&index, &home, id).unwrap();
        assert_eq!(s.usage.output_tokens, 4);
        assert_eq!(s.model.as_deref(), Some("claude-opus-4-8"));
    }
}
