//! Tolerant serde models for the undocumented `~/.claude` data formats.
//!
//! These describe research-preview internals that drift between Claude Code
//! versions, so **every** field is optional and unknown keys are captured in an
//! `extra` map rather than causing a hard parse failure. Parsing helpers log and
//! skip malformed input instead of panicking.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A single line from a `projects/<encoded-cwd>/<session-id>.jsonl` transcript.
///
/// `tool_use` / `tool_result` are **not** top-level types — they appear as blocks
/// inside `message.content` (see [`ContentBlock`]).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct TranscriptEvent {
    #[serde(rename = "type", default)]
    pub event_type: String,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default, rename = "parentUuid")]
    pub parent_uuid: Option<String>,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default, rename = "sessionId")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default, rename = "gitBranch")]
    pub git_branch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default, rename = "isSidechain")]
    pub is_sidechain: Option<bool>,
    #[serde(default)]
    pub message: Option<Message>,
    /// Top-level `content` (e.g. on `system` events it is a plain string).
    #[serde(default)]
    pub content: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `message` object on `user` / `assistant` events.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Message {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub content: Option<MessageContent>,
    #[serde(default, rename = "stop_reason")]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub usage: Option<Usage>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `message.content` is either a plain string or an array of typed blocks.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

impl MessageContent {
    /// Best-effort flattening to displayable text (text + thinking blocks).
    pub fn to_text(&self) -> String {
        match self {
            MessageContent::Text(s) => s.clone(),
            MessageContent::Blocks(blocks) => blocks
                .iter()
                .filter_map(|b| b.text.clone())
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    /// Names of any `tool_use` blocks in this message.
    pub fn tool_uses(&self) -> Vec<String> {
        match self {
            MessageContent::Text(_) => Vec::new(),
            MessageContent::Blocks(blocks) => blocks
                .iter()
                .filter(|b| b.block_type == "tool_use")
                .filter_map(|b| b.name.clone())
                .collect(),
        }
    }
}

/// A typed block inside `message.content`: `text`, `thinking`, `tool_use`,
/// `tool_result`, etc.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ContentBlock {
    #[serde(rename = "type", default)]
    pub block_type: String,
    #[serde(default)]
    pub text: Option<String>,
    /// `tool_use`: tool name.
    #[serde(default)]
    pub name: Option<String>,
    /// `tool_use`: block id.
    #[serde(default)]
    pub id: Option<String>,
    /// `tool_result`: the id of the originating `tool_use`.
    #[serde(default, rename = "tool_use_id")]
    pub tool_use_id: Option<String>,
    /// `tool_use`: tool input arguments.
    #[serde(default)]
    pub input: Option<Value>,
    /// `tool_result`: result payload (string or array).
    #[serde(default)]
    pub content: Option<Value>,
    #[serde(default, rename = "is_error")]
    pub is_error: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `message.usage` token accounting.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Usage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_input_tokens: Option<u64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Usage {
    /// Sum of all input + output token counts (cache-read excluded from "new"
    /// tokens but included here as a coarse total of tokens processed).
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens.unwrap_or(0)
            + self.output_tokens.unwrap_or(0)
            + self.cache_creation_input_tokens.unwrap_or(0)
            + self.cache_read_input_tokens.unwrap_or(0)
    }
}

/// Parse a single transcript line. Returns `None` (and logs at debug) for blank
/// lines or lines that don't deserialize — never panics.
pub fn parse_transcript_line(line: &str) -> Option<TranscriptEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    match serde_json::from_str::<TranscriptEvent>(trimmed) {
        Ok(ev) => Some(ev),
        Err(e) => {
            tracing::debug!(error = %e, "skipping unparseable transcript line");
            None
        }
    }
}

/// Parse a whole transcript blob into events, skipping malformed lines.
pub fn parse_transcript(blob: &str) -> Vec<TranscriptEvent> {
    blob.lines().filter_map(parse_transcript_line).collect()
}

/// A hook payload as the plugin's `mc-hook` posts it to `/hooks/event`
/// (design §10 B2 "tolerant hook body"). `tool_response` is never
/// materialised (PostToolUse carries the full tool output, up to tens of MB):
/// only its presence is recorded. `tool_input` is kept up to 256 KB of JSON.
///
/// `transcript_path`, `cwd` and `agent_transcript_path` are deliberately NOT
/// captured: files are only ever located by session id (never open a path a
/// hook-token holder chose).
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct HookPayload {
    pub hook_event_name: super::index::loose::LStr,
    pub session_id: super::index::loose::LStr,
    pub agent_id: super::index::loose::LStr,
    pub agent_type: super::index::loose::LStr,
    pub tool_use_id: super::index::loose::LStr,
    pub tool_name: super::index::loose::LStr,
    pub tool_input: super::index::loose::SmallValue<262144>,
    pub tool_response: super::index::loose::Present,
    pub prompt_id: super::index::loose::LStr,
    pub permission_mode: super::index::loose::LStr,
    pub prompt: super::index::loose::CapStr<65536>,
    pub message: super::index::loose::CapStr<4096>,
    pub notification_type: super::index::loose::LStr,
    pub permission_suggestions: Option<Value>,
    pub stop_hook_active: super::index::loose::LBool,
    pub source: super::index::loose::LStr,
    pub reason: super::index::loose::LStr,
    pub trigger: super::index::loose::LStr,
}

impl HookPayload {
    /// Parse a hook body; `None` when it is not a JSON object.
    pub fn parse(body: &[u8]) -> Option<Self> {
        let first = body.iter().find(|b| !b.is_ascii_whitespace())?;
        if *first != b'{' {
            return None;
        }
        serde_json::from_slice::<Self>(body).ok()
    }

    /// The session id, only when it is a canonical UUID.
    pub fn valid_session_id(&self) -> Option<&str> {
        self.session_id
            .get()
            .filter(|s| super::ids::is_session_id(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_assistant_event_with_usage_and_blocks() {
        let json = r#"{"type":"assistant","uuid":"u1","parentUuid":"p0","timestamp":"2026-06-23T08:59:08.494Z","sessionId":"s1","cwd":"/x","gitBranch":"main","message":{"role":"assistant","model":"claude-opus","stop_reason":"end_turn","content":[{"type":"text","text":"hello"},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"},"caller":"x"}],"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100}}}"#;
        let ev = parse_transcript_line(json).unwrap();
        assert_eq!(ev.event_type, "assistant");
        let msg = ev.message.unwrap();
        assert_eq!(msg.model.as_deref(), Some("claude-opus"));
        let content = msg.content.unwrap();
        assert_eq!(content.to_text(), "hello");
        assert_eq!(content.tool_uses(), vec!["Bash".to_string()]);
        let usage = msg.usage.unwrap();
        assert_eq!(usage.input_tokens, Some(10));
        assert_eq!(usage.total_tokens(), 115);
    }

    #[test]
    fn parses_system_event_with_string_content() {
        let json =
            r#"{"type":"system","subtype":"informational","content":"Auto mode lets Claude..."}"#;
        let ev = parse_transcript_line(json).unwrap();
        assert_eq!(ev.event_type, "system");
        assert_eq!(ev.subtype.as_deref(), Some("informational"));
        assert!(ev.content.is_some());
    }

    #[test]
    fn parses_tool_result_block() {
        let json = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok","is_error":false}]}}"#;
        let ev = parse_transcript_line(json).unwrap();
        let MessageContent::Blocks(blocks) = ev.message.unwrap().content.unwrap() else {
            panic!("expected blocks");
        };
        assert_eq!(blocks[0].block_type, "tool_result");
        assert_eq!(blocks[0].tool_use_id.as_deref(), Some("t1"));
        assert_eq!(blocks[0].is_error, Some(false));
    }

    #[test]
    fn skips_blank_and_garbage_lines() {
        assert!(parse_transcript_line("").is_none());
        assert!(parse_transcript_line("   ").is_none());
        assert!(parse_transcript_line("{not json").is_none());
        let blob = "\n{\"type\":\"user\"}\ngarbage\n{\"type\":\"assistant\"}\n";
        let events = parse_transcript(blob);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn hook_payload_skips_tool_response_and_paths() {
        let big = "x".repeat(5 * 1024 * 1024);
        let body = format!(
            r#"{{"hook_event_name":"PostToolUse","session_id":"e2b6972f-7126-4f6e-a490-5ce75cb6a9f9","tool_name":"Read","tool_input":{{"file_path":"/a"}},"tool_response":{{"content":"{big}"}},"transcript_path":"/etc/passwd","cwd":"/","permission_mode":"default"}}"#
        );
        let p = HookPayload::parse(body.as_bytes()).unwrap();
        assert_eq!(p.hook_event_name.get(), Some("PostToolUse"));
        assert!(p.tool_response.0);
        assert!(p.tool_input.0.is_some());
        assert_eq!(
            p.valid_session_id(),
            Some("e2b6972f-7126-4f6e-a490-5ce75cb6a9f9")
        );
        assert_eq!(p.permission_mode.get(), Some("default"));
        let bad = HookPayload::parse(br#"{"session_id":"../../x","tool_input":7}"#).unwrap();
        assert!(bad.valid_session_id().is_none());
        assert!(HookPayload::parse(b"[1,2]").is_none());
    }
}
