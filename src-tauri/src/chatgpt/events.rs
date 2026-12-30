//! What happens in a ChatGPT conversation, as transcript events: Codex's
//! *items* (a message, a command, a file change, a picture, …) become the
//! same [`UiEvent`]s Claude's transcripts do, so every screen that shows a
//! session shows these too.
//!
//! Pure functions over the item as Codex sent it. An item this build does
//! not know shows nothing; a field that is missing or of another type is
//! left out.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::claude::model::{UiEvent, UiImage, UiKind, UiPatch, UiPlan, UiResult, UiRole, UiTool};
use crate::claude::uievents::{tool_summary_in, truncate_bytes, RESULT_TEXT_MAX};

/// Patch lines shown per change.
const PATCH_LINES_MAX: usize = 200;
/// A longer line of a change is cut.
const LINE_CHARS_MAX: usize = 2000;
/// The longest text of an event.
const TEXT_MAX: usize = 256 * 1024;

fn text_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

/// The id Codex gave an item, when it is one we can put in a path.
pub fn id_of(item: &Value) -> Option<&str> {
    item.get("id")
        .and_then(Value::as_str)
        .filter(|id| crate::claude::ids::is_simple_id(id))
}

/// Codex's name of what an item is (`agentMessage`, …).
pub fn kind_of(item: &Value) -> &str {
    item.get("type").and_then(Value::as_str).unwrap_or("")
}

/// How a picture it makes shows, as a call of a tool.
pub const PICTURE_TOOL: &str = "ImageGeneration";

/// Where a picture of a conversation is served.
fn picture_ref(session: &str, turn: &str, item: &str, n: usize) -> String {
    format!("/api/sessions/{session}/pictures/{turn}/{item}/{n}")
}

/// A picture ChatGPT made, among a conversation's events.
#[derive(Debug, Clone, Copy)]
pub struct Drawn<'a> {
    pub event: &'a UiEvent,
    pub image: &'a UiImage,
    /// What it was asked for with (may be empty).
    pub prompt: &'a str,
}

/// The pictures ChatGPT made, in their order: each belongs to a call of the
/// picture tool. Not the ones it was shown, nor a screenshot another tool
/// answered with.
pub fn made_in(events: &[UiEvent]) -> Vec<Drawn<'_>> {
    let mut asked: HashMap<&str, &str> = HashMap::new();
    let mut out = Vec::new();
    for event in events {
        if let Some(tool) = event.tool.as_ref().filter(|t| t.name == PICTURE_TOOL) {
            let words = tool.input.as_ref().and_then(|i| i.get("prompt"));
            asked.insert(&tool.id, words.and_then(Value::as_str).unwrap_or(""));
        }
        let Some(image) = &event.image else { continue };
        // `…/<turn>/<item>/<n>`.
        let item = image.reference.rsplit('/').nth(1);
        if let Some(prompt) = item.and_then(|i| asked.get(i)) {
            out.push(Drawn {
                event,
                image,
                prompt,
            });
        }
    }
    out
}

/// One item, done, as events. `cwd`: the conversation's folder, for paths
/// inside it.
pub fn events_of(session: &str, turn: &str, item: &Value, cwd: Option<&str>) -> Vec<UiEvent> {
    let Some(id) = id_of(item) else {
        return Vec::new();
    };
    let ts = item
        .get("completedAtMs")
        .or_else(|| item.get("startedAtMs"))
        .and_then(Value::as_i64);
    let event = |n: usize, role: UiRole, kind: UiKind| UiEvent {
        id: format!("{id}:{n}"),
        message_id: Some(id.to_string()),
        ts,
        role,
        kind,
        ..UiEvent::default()
    };
    let said = |kind: UiKind, text: &str| {
        let mut e = event(0, UiRole::Assistant, kind);
        e.text = Some(truncate_bytes(text, TEXT_MAX).0);
        vec![e]
    };
    // A tool call and what came of it.
    let call = |name: &str, input: Value, result: UiResult| {
        let mut tool = event(0, UiRole::Assistant, UiKind::Tool);
        tool.tool = Some(UiTool {
            id: id.to_string(),
            name: name.to_string(),
            summary: tool_summary_in(name, Some(&input), cwd),
            input: Some(input),
        });
        let mut done = event(1, UiRole::User, UiKind::Result);
        done.result = Some(UiResult {
            tool_use_id: id.to_string(),
            ..result
        });
        vec![tool, done]
    };
    let status = item.get("status").and_then(Value::as_str).unwrap_or("");
    let failed = matches!(status, "failed" | "declined");

    match kind_of(item) {
        "userMessage" => {
            let mut out = Vec::new();
            let content = item.get("content").and_then(Value::as_array);
            for (n, part) in content.into_iter().flatten().enumerate() {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = text_of(part, "text") {
                            let mut e = event(n, UiRole::User, UiKind::Prompt);
                            e.text = Some(truncate_bytes(text, TEXT_MAX).0);
                            out.push(e);
                        }
                    }
                    Some("image" | "localImage") => {
                        let mut e = event(n, UiRole::User, UiKind::Image);
                        e.image = Some(UiImage {
                            media_type: "image/png".into(),
                            reference: picture_ref(session, turn, id, n),
                        });
                        out.push(e);
                    }
                    _ => {}
                }
            }
            out
        }
        "agentMessage" => {
            let mut out = text_of(item, "text")
                .map(|t| said(UiKind::Text, t))
                .unwrap_or_default();
            // Its last words of the turn, or some on the way.
            let ends_turn = match text_of(item, "phase") {
                Some("final_answer") => Some(true),
                Some("commentary") => Some(false),
                _ => None,
            };
            out.iter_mut().for_each(|e| e.ends_turn = ends_turn);
            out
        }
        "reasoning" => {
            let parts = |key: &str| {
                item.get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            };
            let mut text = parts("summary");
            if text.is_empty() {
                text = parts("content");
            }
            if text.is_empty() {
                Vec::new()
            } else {
                said(UiKind::Thinking, &text)
            }
        }
        "plan" => text_of(item, "text")
            .map(|t| {
                let mut e = event(0, UiRole::Assistant, UiKind::Plan);
                e.plan = Some(UiPlan {
                    text: truncate_bytes(t, TEXT_MAX).0,
                });
                vec![e]
            })
            .unwrap_or_default(),
        "commandExecution" => {
            let command = plain_command(text_of(item, "command").unwrap_or(""));
            let code = item.get("exitCode").and_then(Value::as_i64);
            let output = item
                .get("aggregatedOutput")
                .and_then(Value::as_str)
                .unwrap_or("");
            let (text, cut) = truncate_bytes(output, RESULT_TEXT_MAX);
            let text = match (status, code) {
                ("declined", _) => "Not allowed.".to_string(),
                (_, Some(c)) if c != 0 && text.trim().is_empty() => format!("Exit code {c}"),
                _ => text,
            };
            call(
                "Bash",
                json!({ "command": command }),
                UiResult {
                    is_error: failed || code.is_some_and(|c| c != 0),
                    text: Some(text),
                    truncated: cut.then_some(true),
                    ..UiResult::default()
                },
            )
        }
        "fileChange" => item
            .get("changes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
            .flat_map(|(n, change)| change_events(id, n, change, status, cwd, &event))
            .collect(),
        "mcpToolCall" => {
            let name = tool_name(item);
            let error = item
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str);
            let result = item.get("result");
            let text = error
                .map(str::to_string)
                .unwrap_or_else(|| content_text(result.and_then(|r| r.get("content"))));
            let (text, cut) = truncate_bytes(&text, RESULT_TEXT_MAX);
            let mut out = call(
                &name,
                item.get("arguments").cloned().unwrap_or(Value::Null),
                UiResult {
                    is_error: failed || error.is_some(),
                    text: Some(text),
                    truncated: cut.then_some(true),
                    ..UiResult::default()
                },
            );
            for (n, _) in pictures_of(item).iter().enumerate() {
                let mut e = event(2 + n, UiRole::Assistant, UiKind::Image);
                e.image = Some(UiImage {
                    media_type: "image/png".into(),
                    reference: picture_ref(session, turn, id, n),
                });
                out.push(e);
            }
            out
        }
        "dynamicToolCall" => {
            let (text, cut) =
                truncate_bytes(&content_text(item.get("contentItems")), RESULT_TEXT_MAX);
            call(
                text_of(item, "tool").unwrap_or("Tool"),
                item.get("arguments").cloned().unwrap_or(Value::Null),
                UiResult {
                    is_error: failed || item.get("success").and_then(Value::as_bool) == Some(false),
                    text: Some(text),
                    truncated: cut.then_some(true),
                    ..UiResult::default()
                },
            )
        }
        "webSearch" => {
            let query = text_of(item, "query")
                .or_else(|| {
                    item.get("action")
                        .and_then(|a| text_of(a, "url").or_else(|| text_of(a, "query")))
                })
                .unwrap_or("");
            if query.is_empty() {
                return Vec::new();
            }
            let found = item
                .get("results")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| {
                    let title = text_of(r, "title");
                    let url = text_of(r, "url");
                    match (title, url) {
                        (Some(t), Some(u)) => Some(format!("{t}\n{u}")),
                        (Some(one), None) | (None, Some(one)) => Some(one.to_string()),
                        (None, None) => None,
                    }
                })
                .take(20)
                .collect::<Vec<_>>()
                .join("\n");
            call(
                "WebSearch",
                json!({ "query": query }),
                UiResult {
                    text: Some(truncate_bytes(&found, RESULT_TEXT_MAX).0),
                    ..UiResult::default()
                },
            )
        }
        "imageGeneration" => {
            let prompt = text_of(item, "revisedPrompt").unwrap_or("").to_string();
            let refused = item.get("failure").filter(|f| !f.is_null());
            let why = refused.map(|f| {
                if f.get("type").and_then(Value::as_str) == Some("usageLimitExceeded") {
                    return "The plan's limit for pictures is reached for now.".to_string();
                }
                text_of(f, "message")
                    .unwrap_or("The picture could not be made.")
                    .to_string()
            });
            // Its bytes may be left out of a long history: they are asked
            // for when the picture is shown.
            let made = why.is_none() && !failed;
            let mut out = call(
                PICTURE_TOOL,
                json!({ "prompt": prompt }),
                UiResult {
                    is_error: !made,
                    text: Some(match (made, why) {
                        (true, _) => "Picture made.".into(),
                        (false, Some(why)) => why,
                        (false, None) => "The picture could not be made.".into(),
                    }),
                    ..UiResult::default()
                },
            );
            if made {
                let mut e = event(2, UiRole::Assistant, UiKind::Image);
                e.image = Some(UiImage {
                    media_type: "image/png".into(),
                    reference: picture_ref(session, turn, id, 0),
                });
                out.push(e);
            }
            out
        }
        "imageView" => {
            let path = text_of(item, "path").unwrap_or("");
            call(
                "Read",
                json!({ "file_path": path }),
                UiResult {
                    text: Some("Looked at the picture.".into()),
                    ..UiResult::default()
                },
            )
        }
        "collabAgentToolCall" => {
            let what = text_of(item, "prompt").unwrap_or("Another agent");
            call(
                "Agent",
                json!({ "description": what.lines().next().unwrap_or(what), "prompt": what }),
                UiResult {
                    is_error: failed,
                    ..UiResult::default()
                },
            )
        }
        "contextCompaction" => {
            let mut e = event(0, UiRole::System, UiKind::Compact);
            e.text = Some("Earlier messages were summarized to make room.".into());
            vec![e]
        }
        _ => Vec::new(),
    }
}

/// The file of a picture this item made, as Codex saved it.
pub fn made_at(item: &Value) -> Option<&str> {
    let good = kind_of(item) == "imageGeneration"
        && item.get("failure").is_none_or(Value::is_null)
        && item.get("status").and_then(Value::as_str) != Some("failed");
    good.then(|| text_of(item, "savedPath")).flatten()
}

/// The events of one file's change: the call and its patch.
fn change_events(
    item: &str,
    n: usize,
    change: &Value,
    status: &str,
    cwd: Option<&str>,
    event: &dyn Fn(usize, UiRole, UiKind) -> UiEvent,
) -> Vec<UiEvent> {
    let Some(path) = text_of(change, "path") else {
        return Vec::new();
    };
    let how = change_kind(change);
    let to = moved_to(change, cwd);
    let id = format!("{item}-{n}");
    let name = if how == "add" { "Write" } else { "Edit" };
    let input = json!({ "file_path": path });
    let mut tool = event(2 * n, UiRole::Assistant, UiKind::Tool);
    tool.tool = Some(UiTool {
        id: id.clone(),
        name: name.into(),
        summary: tool_summary_in(name, Some(&input), cwd),
        input: Some(input),
    });
    let mut done = event(2 * n + 1, UiRole::User, UiKind::Result);
    let (hunks, _, more) = change_hunks(change, PATCH_LINES_MAX);
    let is_error = matches!(status, "failed" | "declined");
    done.result = Some(UiResult {
        tool_use_id: id,
        is_error,
        text: match status {
            "declined" => Some("Not allowed.".into()),
            "failed" => Some("The change could not be made.".into()),
            _ if how == "delete" => Some("Deleted.".into()),
            _ => to.map(|to| format!("Moved to {to}.")),
        },
        patch: (!is_error && !hunks.is_empty()).then(|| UiPatch {
            path: path.to_string(),
            hunks,
        }),
        truncated: (more > 0).then_some(true),
    });
    vec![tool, done]
}

/// Where a change moves its file to.
pub fn moved_to(change: &Value, cwd: Option<&str>) -> Option<String> {
    let to = change.get("kind").and_then(|k| text_of(k, "move_path"))?;
    let to = Path::new(cwd.unwrap_or("")).join(to);
    Some(to.to_string_lossy().into_owned())
}

/// One file's change (of a `fileChange`) as the hunks a patch shows, at most
/// `max` lines of it; how many those are, and how many more there would be.
pub fn change_hunks(change: &Value, max: usize) -> (Vec<Value>, usize, usize) {
    let how = change_kind(change);
    let diff = change.get("diff").and_then(Value::as_str).unwrap_or("");
    // Codex says a move once more below the diff.
    let moved = change.get("kind").and_then(|k| text_of(k, "move_path"));
    let said = moved.map(|to| format!("\n\nMoved to: {to}"));
    let diff = said
        .and_then(|said| diff.strip_suffix(&said))
        .unwrap_or(diff);
    hunks_of(how, diff, max)
}

/// `add`, `delete` or `update`.
fn change_kind(change: &Value) -> &str {
    change
        .get("kind")
        .and_then(|k| k.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("update")
}

/// A line of a change, cut (and said so) when it is a very long one.
fn line_of(sign: Option<char>, line: &str) -> String {
    let mut out: String = sign.into_iter().collect();
    match line.char_indices().nth(LINE_CHARS_MAX) {
        None => out.push_str(line),
        Some((at, _)) => {
            let more = line[at..].chars().count();
            out.push_str(&line[..at]);
            out.push_str(&format!("… (+{more} characters)"));
        }
    }
    out
}

/// A change's diff as the hunks a patch shows (`{oldStart, oldLines,
/// newStart, newLines, lines}`), at most `max` lines of it; how many those
/// are, and how many were left out. A new or deleted file's diff is its text.
fn hunks_of(how: &str, diff: &str, max: usize) -> (Vec<Value>, usize, usize) {
    if diff.is_empty() {
        return (Vec::new(), 0, 0);
    }
    if how != "update" {
        let all = diff.lines().count();
        let sign = if how == "add" { '+' } else { '-' };
        let lines: Vec<String> = diff
            .lines()
            .take(max)
            .map(|l| line_of(Some(sign), l))
            .collect();
        let (old, new) = if how == "add" { (0, all) } else { (all, 0) };
        let hunk = json!({
            "oldStart": usize::from(old > 0), "oldLines": old,
            "newStart": usize::from(new > 0), "newLines": new,
            "lines": lines,
        });
        return (vec![hunk], all.min(max), all.saturating_sub(max));
    }
    struct Hunk {
        old: usize,
        new: usize,
        lines: Vec<String>,
    }
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut shown, mut more) = (0, 0);
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("@@") {
            let start = |sign: char| {
                rest.split_whitespace()
                    .find_map(|w| w.strip_prefix(sign))
                    .and_then(|w| w.split(',').next())
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(1)
            };
            hunks.push(Hunk {
                old: start('-'),
                new: start('+'),
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            // `--- a`, `+++ b` before the first hunk.
            continue;
        };
        if line.starts_with('\\') {
            continue;
        }
        if shown == max {
            more += 1;
            continue;
        }
        shown += 1;
        hunk.lines.push(if line.is_empty() {
            " ".into()
        } else {
            line_of(None, line)
        });
    }
    let hunks = hunks
        .into_iter()
        .filter(|h| !h.lines.is_empty())
        .map(|h| {
            let count = |sign: char| h.lines.iter().filter(|l| !l.starts_with(sign)).count();
            json!({
                "oldStart": h.old, "oldLines": count('+'),
                "newStart": h.new, "newLines": count('-'),
                "lines": h.lines,
            })
        })
        .collect();
    (hunks, shown, more)
}

/// What an MCP call's tool is named here: Mother Claude's own as Claude's
/// sessions have them, another server's as `mcp__<server>__<tool>`.
pub fn tool_name(item: &Value) -> String {
    let server = text_of(item, "server").unwrap_or("mcp");
    let tool = text_of(item, "tool").unwrap_or("tool");
    if server == super::tools::SERVER {
        return format!("{}{tool}", crate::mcp::plugin::TOOL_PREFIX);
    }
    format!("mcp__{server}__{tool}")
}

/// The text of a tool's content (`[{type: text, text}, …]`).
fn content_text(content: Option<&Value>) -> String {
    content
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| match c.get("type").and_then(Value::as_str) {
            Some("text" | "inputText") => text_of(c, "text").map(str::to_string),
            Some("resource_link") => text_of(c, "name").map(|n| format!("[{n}]")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A picture of an item, where its bytes are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    /// Inline, base64 (without a `data:` prefix).
    Data(String),
    /// A file on this computer.
    File(String),
}

fn inline(data: &str) -> Option<Picture> {
    let data = data.split_once(";base64,").map_or(data, |(_, d)| d);
    (!data.is_empty() && !data.starts_with("http")).then(|| Picture::Data(data.to_string()))
}

/// The pictures of an item, in the order the events name them. A person's
/// message counts every part of it (its text too), as its events do: a part
/// that is no picture is left out of the list but keeps its place through
/// [`picture_at`].
pub fn pictures_of(item: &Value) -> Vec<Picture> {
    match kind_of(item) {
        "userMessage" => {
            let parts = item
                .get("content")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            (0..parts).filter_map(|n| picture_at(item, n)).collect()
        }
        _ => (0..32).map_while(|n| picture_at(item, n)).collect(),
    }
}

/// The picture `n` of an item, as its event's reference counts.
pub fn picture_at(item: &Value, n: usize) -> Option<Picture> {
    match kind_of(item) {
        "userMessage" => {
            let part = item.get("content")?.as_array()?.get(n)?;
            match part.get("type").and_then(Value::as_str)? {
                "image" => inline(text_of(part, "url")?),
                "localImage" => Some(Picture::File(text_of(part, "path")?.to_string())),
                _ => None,
            }
        }
        "imageGeneration" if n == 0 => text_of(item, "savedPath")
            .map(|p| Picture::File(p.to_string()))
            .or_else(|| inline(text_of(item, "result")?)),
        "mcpToolCall" => item
            .get("result")?
            .get("content")?
            .as_array()?
            .iter()
            .filter(|c| c.get("type").and_then(Value::as_str) == Some("image"))
            .nth(n)
            .and_then(|c| inline(text_of(c, "data")?)),
        _ => None,
    }
}

/// A command without the shell Codex runs it in: `/bin/zsh -lc 'ls -la'` →
/// `ls -la`. Anything else stays as it is.
pub fn plain_command(command: &str) -> String {
    let words = words_of(command);
    let program = words.first().map(|w| {
        w.rsplit(['/', '\\'])
            .next()
            .unwrap_or(w)
            .to_ascii_lowercase()
    });
    let program = program.as_deref().map(|p| p.trim_end_matches(".exe"));
    match (program, words.get(1).map(String::as_str)) {
        (Some("sh" | "bash" | "zsh" | "dash" | "fish"), Some("-c" | "-lc" | "-ic" | "-lic"))
            if words.len() == 3 =>
        {
            words[2].clone()
        }
        (Some("powershell" | "pwsh"), Some(_)) => {
            let at = words
                .iter()
                .position(|w| w.eq_ignore_ascii_case("-command") || w == "-c");
            match at {
                Some(at) if at + 1 < words.len() => words[at + 1..].join(" "),
                _ => command.to_string(),
            }
        }
        _ => command.to_string(),
    }
}

/// What a backslash outside quotes keeps a shell from reading. Before
/// anything else it is shown: a path as Windows writes it.
const ESCAPED: &str = "'\"\\$`&|;<>()[]{}*?#~! \t\n";

/// A command line's words, its quotes read as a POSIX shell does: Codex
/// writes them so on Windows too. None when a quote stays open.
fn words_of(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => w.push(c),
                        None => return Vec::new(),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => w.push(c),
                            Some(c) => {
                                w.push('\\');
                                w.push(c);
                            }
                            None => return Vec::new(),
                        },
                        Some(c) => w.push(c),
                        None => return Vec::new(),
                    }
                }
            }
            '\\' => {
                let w = word.get_or_insert_with(String::new);
                match chars.next() {
                    Some(c) if ESCAPED.contains(c) => w.push(c),
                    Some(c) => w.extend(['\\', c]),
                    None => w.push('\\'),
                }
            }
            c if c.is_whitespace() => words.extend(word.take()),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";

    fn kinds(events: &[UiEvent]) -> Vec<UiKind> {
        events.iter().map(|e| e.kind).collect()
    }

    fn events(item: Value) -> Vec<UiEvent> {
        events_of(S, "turn-1", &item, Some("/work"))
    }

    #[test]
    fn messages_keep_their_ids_and_times() {
        let e = events(
            json!({ "type": "agentMessage", "id": "msg_1", "text": "Hello",
            "phase": "final_answer", "startedAtMs": 1, "completedAtMs": 2 }),
        );
        assert_eq!(kinds(&e), [UiKind::Text]);
        assert_eq!(e[0].id, "msg_1:0");
        assert_eq!(e[0].message_id.as_deref(), Some("msg_1"));
        assert_eq!((e[0].role, e[0].ts), (UiRole::Assistant, Some(2)));
        // Its last words of the turn, or some on the way; an older Codex does not say.
        assert_eq!(e[0].ends_turn, Some(true));
        for (phase, ends_turn) in [(json!("commentary"), Some(false)), (Value::Null, None)] {
            let item = json!({ "type": "agentMessage", "id": "m", "text": "Hm", "phase": phase });
            assert_eq!(events(item)[0].ends_turn, ends_turn);
        }

        let e = events(json!({ "type": "userMessage", "id": "u1", "content": [
            { "type": "text", "text": "Look", "text_elements": [] },
            { "type": "image", "url": "data:image/png;base64,AAAA" },
            { "type": "mention", "name": "x", "path": "y" },
            { "type": "localImage", "path": "/tmp/a.png" },
        ] }));
        assert_eq!(kinds(&e), [UiKind::Prompt, UiKind::Image, UiKind::Image]);
        assert_eq!(
            e[2].image.as_ref().unwrap().reference,
            format!("/api/sessions/{S}/pictures/turn-1/u1/3")
        );
    }

    #[test]
    fn a_command_is_shown_without_its_shell() {
        let e = events(json!({ "type": "commandExecution", "id": "exec-1",
            "command": "/bin/zsh -lc 'curl -sI https://example.com | head -1'",
            "status": "completed", "aggregatedOutput": "HTTP/2 200 \r\n", "exitCode": 0 }));
        assert_eq!(kinds(&e), [UiKind::Tool, UiKind::Result]);
        let tool = e[0].tool.as_ref().unwrap();
        assert_eq!(tool.name, "Bash");
        assert_eq!(tool.summary, "curl -sI https://example.com | head -1");
        let r = e[1].result.as_ref().unwrap();
        assert_eq!((r.is_error, r.tool_use_id.as_str()), (false, "exec-1"));

        let e = events(
            json!({ "type": "commandExecution", "id": "exec-2", "command": "false",
            "status": "failed", "aggregatedOutput": null, "exitCode": 1 }),
        );
        let r = e[1].result.as_ref().unwrap();
        assert!(r.is_error);
        assert_eq!(r.text.as_deref(), Some("Exit code 1"));
        let e = events(
            json!({ "type": "commandExecution", "id": "exec-3", "command": "rm x",
            "status": "declined" }),
        );
        assert_eq!(
            e[1].result.as_ref().unwrap().text.as_deref(),
            Some("Not allowed.")
        );
    }

    #[test]
    fn shells_are_taken_off_only_when_they_are_shells() {
        for (line, plain) in [
            ("/bin/bash -lc 'echo '\\''hi'\\'''", "echo 'hi'"),
            ("bash -c \"echo \\\"hi\\\"\"", "echo \"hi\""),
            ("pwsh.exe -NoProfile -Command Get-Date", "Get-Date"),
            // As Codex writes them on Windows, and with nothing in quotes.
            (
                r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "Get-Item 'C:\\a b'""#,
                r"Get-Item 'C:\a b'",
            ),
            (
                r#"pwsh -Command 'Set-Content "$env:TEMP'"\\it's.txt\" x""#,
                r#"Set-Content "$env:TEMP\it's.txt" x"#,
            ),
            (
                r"pwsh -c Get-Item C:\work\..\a.txt",
                r"Get-Item C:\work\..\a.txt",
            ),
            ("git status", "git status"),
            ("zsh script.sh", "zsh script.sh"),
            ("/bin/zsh -lc 'open", "/bin/zsh -lc 'open"),
        ] {
            assert_eq!(plain_command(line), plain, "{line}");
        }
    }

    #[test]
    fn changes_show_their_patch() {
        let e = events(
            json!({ "type": "fileChange", "id": "exec-4", "status": "completed",
            "changes": [
                { "path": "/work/hello.txt", "kind": { "type": "add" }, "diff": "hello\nyou\n" },
                { "path": "/work/a.rs", "kind": { "type": "update", "move_path": null },
                  "diff": "--- a\n+++ b\n@@ -3,2 +3,3 @@\n one\n-two\n+2\n+3\n\\ No newline at end of file\n" },
            ] }),
        );
        assert_eq!(
            kinds(&e),
            [UiKind::Tool, UiKind::Result, UiKind::Tool, UiKind::Result]
        );
        assert_eq!(e[0].tool.as_ref().unwrap().name, "Write");
        assert_eq!(e[0].tool.as_ref().unwrap().summary, "hello.txt");
        let patch = e[1].result.as_ref().unwrap().patch.as_ref().unwrap();
        assert_eq!(patch.hunks[0]["lines"], json!(["+hello", "+you"]));
        assert_eq!(patch.hunks[0]["newLines"], 2);
        let patch = e[3].result.as_ref().unwrap().patch.as_ref().unwrap();
        assert_eq!(
            patch.hunks[0],
            json!({ "oldStart": 3, "oldLines": 2, "newStart": 3, "newLines": 3,
                "lines": [" one", "-two", "+2", "+3"] })
        );
        // Every event has an id of its own.
        let ids: std::collections::HashSet<_> = e.iter().map(|e| &e.id).collect();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn a_long_patch_is_cut() {
        let shown = |hunks: &[Value]| hunks[0]["lines"].as_array().unwrap().len();
        let long = "x\n".repeat(500);
        let (hunks, lines, more) = hunks_of("add", &long, 200);
        assert_eq!((shown(&hunks), lines, more), (200, 200, 300));
        assert_eq!(hunks[0]["newLines"], 500);
        let update = format!("@@ -1 +1 @@\n{}", "+x\n".repeat(500));
        let (hunks, lines, more) = hunks_of("update", &update, 200);
        assert_eq!((shown(&hunks), lines, more), (200, 200, 300));
        // A very long line too, and it says so.
        let (hunks, ..) = hunks_of("add", &"é".repeat(LINE_CHARS_MAX + 7), 200);
        let line = hunks[0]["lines"][0].as_str().unwrap();
        assert!(line.starts_with("+é") && line.ends_with("é… (+7 characters)"));
    }

    #[test]
    fn a_moved_file_says_where_to() {
        let e = events(
            json!({ "type": "fileChange", "id": "exec-6", "status": "completed",
            "changes": [{ "path": "/work/a.txt", "kind": { "type": "update", "move_path": "b/c.txt" },
                "diff": "@@ -1 +1 @@\n-x\n+y\n\nMoved to: b/c.txt" }] }),
        );
        let result = e[1].result.as_ref().unwrap();
        let says = result.text.as_deref().unwrap().replace('\\', "/");
        assert_eq!(says, "Moved to /work/b/c.txt.");
        let patch = result.patch.as_ref().unwrap();
        assert_eq!(patch.hunks[0]["lines"], json!(["-x", "+y"]));
    }

    #[test]
    fn a_picture_is_shown_with_what_it_was_asked_for() {
        let e = events(
            json!({ "type": "imageGeneration", "id": "exec-5", "status": "completed",
            "revisedPrompt": "A blue circle", "failure": null, "savedPath": "/c/generated_images/t/x.png",
            "result": "aGVsbG8=" }),
        );
        assert_eq!(kinds(&e), [UiKind::Tool, UiKind::Result, UiKind::Image]);
        assert_eq!(
            e[2].image.as_ref().unwrap().reference,
            format!("/api/sessions/{S}/pictures/turn-1/exec-5/0")
        );
        let e = events(
            json!({ "type": "imageGeneration", "id": "exec-6", "status": "failed",
            "failure": { "message": "Not this one." }, "result": "" }),
        );
        assert_eq!(kinds(&e), [UiKind::Tool, UiKind::Result]);
        let r = e[1].result.as_ref().unwrap();
        assert!(r.is_error);
        assert_eq!(r.text.as_deref(), Some("Not this one."));
        let e = events(
            json!({ "type": "imageGeneration", "id": "exec-7", "status": "failed",
            "failure": { "type": "usageLimitExceeded", "limitId": "images", "resetsAt": 1 } }),
        );
        assert!(e[1]
            .result
            .as_ref()
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .contains("limit for pictures"));
    }

    #[test]
    fn pictures_are_found_where_their_events_say() {
        let item = json!({ "type": "userMessage", "id": "u", "content": [
            { "type": "text", "text": "a" },
            { "type": "image", "url": "data:image/png;base64,QUJD" },
            { "type": "image", "url": "https://example.com/x.png" },
        ] });
        assert_eq!(picture_at(&item, 0), None);
        assert_eq!(picture_at(&item, 1), Some(Picture::Data("QUJD".into())));
        // Never fetched from elsewhere.
        assert_eq!(picture_at(&item, 2), None);
        assert_eq!(pictures_of(&item).len(), 1);
        let item = json!({ "type": "imageGeneration", "id": "g", "result": "QUJD" });
        assert_eq!(picture_at(&item, 0), Some(Picture::Data("QUJD".into())));
        assert_eq!(picture_at(&item, 1), None);
        let item = json!({ "type": "mcpToolCall", "id": "m", "result": { "content": [
            { "type": "text", "text": "x" }, { "type": "image", "data": "QUJD", "mimeType": "image/png" } ] } });
        assert_eq!(pictures_of(&item), [Picture::Data("QUJD".into())]);
    }

    #[test]
    fn a_tool_call_shows_what_it_answered() {
        let e = events(
            json!({ "type": "mcpToolCall", "id": "exec-7", "server": "github",
            "tool": "issue_get", "status": "completed", "arguments": { "n": 1 }, "error": null,
            "result": { "content": [ { "type": "text", "text": "Open" },
                                      { "type": "resource_link", "name": "a.wav" } ] } }),
        );
        assert_eq!(e[0].tool.as_ref().unwrap().name, "mcp__github__issue_get");
        assert_eq!(
            e[1].result.as_ref().unwrap().text.as_deref(),
            Some("Open\n[a.wav]")
        );
        let e = events(
            json!({ "type": "mcpToolCall", "id": "exec-8", "server": "s", "tool": "t",
            "status": "failed", "error": { "message": "no" }, "result": null }),
        );
        assert!(e[1].result.as_ref().unwrap().is_error);
    }

    #[test]
    fn the_rest_shows_or_says_nothing() {
        let e = events(
            json!({ "type": "reasoning", "id": "r", "summary": ["One", ""], "content": [] }),
        );
        assert_eq!(kinds(&e), [UiKind::Thinking]);
        assert_eq!(e[0].text.as_deref(), Some("One"));
        assert!(
            events(json!({ "type": "reasoning", "id": "r", "summary": [], "content": [] }))
                .is_empty()
        );
        assert_eq!(
            kinds(&events(
                json!({ "type": "plan", "id": "p", "text": "1. Do it" })
            )),
            [UiKind::Plan]
        );
        assert_eq!(
            kinds(&events(json!({ "type": "contextCompaction", "id": "c" }))),
            [UiKind::Compact]
        );
        let e = events(
            json!({ "type": "webSearch", "id": "w", "query": "news", "action": null,
            "results": [{ "title": "A", "url": "https://a.example" }, 7] }),
        );
        assert_eq!(
            e[1].result.as_ref().unwrap().text.as_deref(),
            Some("A\nhttps://a.example")
        );
        for nothing in [
            json!({ "type": "somethingNew", "id": "x" }),
            json!({ "type": "agentMessage", "id": "../x", "text": "a" }),
            json!({ "type": "agentMessage", "text": "a" }),
            json!({ "type": "agentMessage", "id": "m", "text": "  " }),
            json!("not an item"),
        ] {
            assert!(events(nothing).is_empty());
        }
    }
}
