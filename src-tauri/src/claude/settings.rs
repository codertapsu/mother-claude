//! The user's own launch settings — model / effort — as persisted by the
//! Claude Code pickers (VS Code and CLI both write `~/.claude/settings.json`),
//! plus the account's cached extra model options from `~/.claude.json`.
//!
//! Tolerant reads: these are undocumented research-preview internals, so every
//! field is optional and parse failures degrade to defaults.

use serde::Serialize;
use serde_json::Value;

use super::home::ClaudeHome;
use super::model::AskedBy;
use super::model_list::{Catalog, Model};
use crate::state::AppState;

/// One selectable model for the launch forms.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    /// What a session is started with: a model's full id, or a name that
    /// always means the newest of its kind (`opus`).
    pub value: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Such a name: the model it means now, where Claude Code said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newest: Option<String>,
    /// The efforts it takes, where Claude Code said (none: it has no levels).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub efforts: Option<Vec<String>>,
    /// An older generation.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub older: bool,
}

/// What the spawn/continue forms should offer and pre-select.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchDefaults {
    /// The user's current model selection (settings.json `model`), if any.
    pub model: Option<String>,
    /// The user's current effort selection (settings.json `effortLevel`).
    pub effort: Option<String>,
    /// settings.json `alwaysThinkingEnabled`: `false` turns thinking off for
    /// new sessions; absent or `true` leaves it on for supported models. A
    /// machine default only — never a session's live state.
    pub always_thinking_enabled: Option<bool>,
    /// Models to offer: the ones Claude Code lists for the account + the
    /// current pick; without a list, built-in aliases + account extras + the
    /// current pick.
    pub models: Vec<ModelOption>,
    /// Claude Code listed them itself (`super::model_list`).
    pub models_read: bool,
    /// The model it runs when neither a session nor its settings name one.
    pub usual: Option<String>,
}

/// The fields of the user's settings.json that are read.
#[derive(Debug, Clone, Default, PartialEq)]
struct UserSettings {
    model: Option<String>,
    effort: Option<String>,
    always_thinking_enabled: Option<bool>,
}

/// settings.json → the fields above, all optional.
fn parse_settings(text: &str) -> UserSettings {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return UserSettings::default();
    };
    UserSettings {
        model: v.get("model").and_then(|m| m.as_str()).map(String::from),
        effort: v
            .get("effortLevel")
            .and_then(|e| e.as_str())
            .map(String::from),
        always_thinking_enabled: v.get("alwaysThinkingEnabled").and_then(Value::as_bool),
    }
}

/// The user's `alwaysThinkingEnabled` (settings.json), cached by mtime so the
/// data layer can ask on every refresh.
pub fn always_thinking_enabled(home: &ClaudeHome) -> Option<bool> {
    use std::sync::{Mutex, OnceLock};
    type Cached = Option<(std::path::PathBuf, i64, Option<bool>)>;
    static CACHE: OnceLock<Mutex<Cached>> = OnceLock::new();
    let path = home.user_settings();
    let mtime = std::fs::metadata(&path)
        .ok()
        .map(|m| super::index::stamp_of(&m).mtime)?;
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(g) = cache.lock() {
        if let Some((p, m, v)) = g.as_ref() {
            if *p == path && *m == mtime {
                return *v;
            }
        }
    }
    let value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| parse_settings(&t).always_thinking_enabled);
    if let Ok(mut g) = cache.lock() {
        *g = Some((path, mtime, value));
    }
    value
}

/// Whose wish it is, in these settings `files`, that a person is asked about
/// `tool`: an *ask* rule that names it, whatever else it says, or the setting that
/// closes what is outside of a session's folders. For a session whose hooks do not
/// say what asks (a session of its own tells: `matched_ask_rule`).
pub fn wish(files: &[std::path::PathBuf], tool: &str) -> Option<AskedBy> {
    let read = |f: &std::path::PathBuf| {
        let text = std::fs::read_to_string(f).ok()?;
        let v = serde_json::from_str::<Value>(&text).ok()?;
        v.get("permissions").cloned()
    };
    let all: Vec<Value> = files.iter().filter_map(read).collect();
    let rules = all.iter().filter_map(|p| p.get("ask")?.as_array());
    let names = |r: &Value| names_tool(r.as_str().unwrap_or_default(), tool);
    let closed = |p: &Value| p.get("blockReadsOutsideWorkingDirectories") == Some(&true.into());
    match rules.flatten().any(names) {
        true => Some(AskedBy::Rule),
        false => all.iter().any(closed).then_some(AskedBy::Folders),
    }
}

/// The settings an organization puts on this computer, which hold for every
/// session (as Claude Code reads them: one file, and those of a folder).
pub fn managed_files() -> Vec<std::path::PathBuf> {
    let dir = std::path::Path::new(match () {
        () if cfg!(target_os = "macos") => "/Library/Application Support/ClaudeCode",
        () if cfg!(windows) => r"C:\Program Files\ClaudeCode",
        () => "/etc/claude-code",
    });
    let more = std::fs::read_dir(dir.join("managed-settings.d"));
    let more = more.into_iter().flatten().flatten().map(|e| e.path());
    let more = more.filter(|p| p.extension().is_some_and(|x| x == "json"));
    more.chain([dir.join("managed-settings.json")]).collect()
}

/// Whether a permission rule (`Bash(git push:*)`, `Edit`, `mcp__gh__*`) is about
/// `tool`: a rule for `Edit` is about every tool that changes a file, one for
/// `Read` about every tool that reads one, one for `Bash` about what `Monitor` runs
/// too, one for a server about its tools.
fn names_tool(rule: &str, tool: &str) -> bool {
    let named = rule.split('(').next().unwrap_or_default().trim();
    let family = match tool {
        "Write" | "MultiEdit" | "NotebookEdit" => "Edit",
        "Grep" | "Glob" | "LS" => "Read",
        "Monitor" => "Bash",
        _ => tool,
    };
    let of_server = named.starts_with("mcp__") && tool.starts_with(&format!("{named}__"));
    match named.strip_suffix('*') {
        Some(start) => tool.starts_with(start),
        None => !named.is_empty() && (named == tool || named == family || of_server),
    }
}

/// ~/.claude.json `additionalModelOptionsCache` (and `modelAccessCache`) →
/// extra account-specific model options, shaped `{value, label, description}`.
fn parse_model_cache(text: &str) -> Vec<ModelOption> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in ["additionalModelOptionsCache", "modelAccessCache"] {
        let Some(entries) = v.get(key).and_then(|c| c.as_array()) else {
            continue;
        };
        for entry in entries {
            let Some(value) = entry.get("value").and_then(|s| s.as_str()) else {
                continue;
            };
            // "Opus 5.6 (disabled): update to 2.1.354+ to use it" is a line of
            // its own picker, not a model.
            if super::model_list::is_disabled(entry) {
                continue;
            }
            out.push(ModelOption {
                value: value.to_string(),
                label: entry
                    .get("label")
                    .and_then(|s| s.as_str())
                    .unwrap_or(value)
                    .to_string(),
                description: entry
                    .get("description")
                    .and_then(|s| s.as_str())
                    .map(String::from),
                ..Default::default()
            });
        }
    }
    out
}

/// The names every Claude Code takes, for when it could not say what it
/// offers: no model by its id, which would be a guess.
fn builtin_models() -> Vec<ModelOption> {
    let opt = |value: &str, label: &str, description: &str| ModelOption {
        value: value.into(),
        label: label.into(),
        description: Some(description.into()),
        ..Default::default()
    };
    vec![
        opt(
            "fable",
            "Fable",
            "Most capable — hardest, longest-running tasks",
        ),
        opt("opus", "Opus", "Highly capable general model"),
        opt("sonnet", "Sonnet", "Balanced speed and capability"),
        opt("haiku", "Haiku", "Fastest and lightest"),
    ]
}

/// What Claude Code lists: the names that mean the newest of their kind,
/// then each model by its full id, the older ones last.
fn listed_models(list: &Catalog) -> Vec<ModelOption> {
    let mut out = Vec::new();
    for (name, id) in &list.newest {
        let now = list.model(id);
        out.push(ModelOption {
            value: name.clone(),
            // "opus" → "Opus".
            label: match name.split_at_checked(1) {
                Some((first, rest)) => first.to_uppercase() + rest,
                None => name.clone(),
            },
            description: now.map(|m| m.description.clone()).filter(|d| !d.is_empty()),
            newest: Some(id.clone()),
            efforts: now.map(|m| m.efforts.clone()),
            older: false,
        });
    }
    let (older, current): (Vec<&Model>, Vec<&Model>) = list.models.iter().partition(|m| m.older);
    for m in current.into_iter().chain(older) {
        out.push(ModelOption {
            value: m.id.clone(),
            label: m.name.clone(),
            description: Some(m.description.clone()).filter(|d| !d.is_empty()),
            newest: None,
            efforts: Some(m.efforts.clone()),
            older: m.older,
        });
    }
    out
}

/// Merge what is offered + account cache + the current selection, deduped by
/// value (first occurrence wins, so account labels override nothing offered).
fn merge_models(
    mut out: Vec<ModelOption>,
    current: &Option<String>,
    cached: Vec<ModelOption>,
) -> Vec<ModelOption> {
    for m in cached {
        if !out.iter().any(|o| o.value == m.value) {
            out.push(m);
        }
    }
    if let Some(cur) = current {
        if !out.iter().any(|o| o.value == *cur) {
            out.push(ModelOption {
                value: cur.clone(),
                label: cur.clone(),
                description: Some("Current selection".into()),
                ..Default::default()
            });
        }
    }
    out
}

/// What the launch forms offer under `account`: its settings, and the models
/// Claude Code lists for it ([`super::model_list::list`]: asked now if nobody
/// knows them yet).
pub async fn launch_defaults(state: &AppState, account: &str) -> LaunchDefaults {
    let list = super::model_list::list(state, account).await;
    let home = state.accounts.home(account);
    read_launch_defaults(&home.unwrap_or_else(|| state.home.clone()), list.as_ref())
}

/// Read the launch defaults, tolerantly, from the user's Claude config, with
/// the models Claude Code listed (`list`), if it did.
pub fn read_launch_defaults(home: &ClaudeHome, list: Option<&Catalog>) -> LaunchDefaults {
    let UserSettings {
        model,
        effort,
        always_thinking_enabled,
    } = std::fs::read_to_string(home.user_settings())
        .map(|t| parse_settings(&t))
        .unwrap_or_default();
    let models = match list {
        // (The account's extras are in it already.)
        Some(list) => merge_models(listed_models(list), &model, Vec::new()),
        None => {
            let cached = std::fs::read_to_string(home.claude_json())
                .map(|t| parse_model_cache(&t))
                .unwrap_or_default();
            merge_models(builtin_models(), &model, cached)
        }
    };
    LaunchDefaults {
        model,
        effort,
        always_thinking_enabled,
        models,
        models_read: list.is_some(),
        usual: list.and_then(|l| l.usual.clone()),
    }
}

/// `~/.claude.json` `projects` keys whose workspace-trust dialog was accepted
/// (`hasTrustDialogAccepted`), read streaming (nothing else is kept — the
/// file also holds account data that must never be served). Cached by mtime.
pub fn trusted_projects(home: &ClaudeHome) -> Vec<String> {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, OnceLock};

    use serde::Deserialize;

    use super::index::loose::{LBool, Obj};

    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Entry {
        #[serde(rename = "hasTrustDialogAccepted")]
        trusted: LBool,
    }
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Root {
        projects: Obj<BTreeMap<String, Obj<Entry>>>,
    }

    type Cached = Option<(std::path::PathBuf, i64, Vec<String>)>;
    static CACHE: OnceLock<Mutex<Cached>> = OnceLock::new();
    let path = home.claude_json();
    let mtime = std::fs::metadata(&path)
        .ok()
        .map(|m| super::index::stamp_of(&m).mtime);
    let Some(mtime) = mtime else {
        return Vec::new();
    };
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(g) = cache.lock() {
        if let Some((p, m, v)) = g.as_ref() {
            if *p == path && *m == mtime {
                return v.clone();
            }
        }
    }
    let list: Vec<String> = std::fs::File::open(&path)
        .ok()
        .and_then(|f| serde_json::from_reader::<_, Root>(std::io::BufReader::new(f)).ok())
        .and_then(|r| r.projects.0)
        .map(|m| {
            m.into_iter()
                .filter(|(_, e)| e.get().is_some_and(|e| e.trusted.yes()))
                .map(|(k, _)| k)
                .collect()
        })
        .unwrap_or_default();
    if let Ok(mut g) = cache.lock() {
        *g = Some((path, mtime, list.clone()));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A user who told Claude Code to ask about a tool is asked about it, as far
    /// as the rule's name says, or closed what is outside of a session's folders;
    /// nothing is made of a file that is none.
    #[test]
    fn who_wants_to_be_asked_is_read_from_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let rules = r#"{"permissions":{"ask":["Bash(git push:*)","Edit(.claude/**)",
            "mcp__gh__*","mcp__studio",7],"deny":["WebFetch"],"allow":["Read"]}}"#;
        let files = [
            dir.path().join("none.json"),
            file("odd.json", "{ not json"),
            file("other.json", r#"{"permissions":{"ask":"Read"}}"#),
            file("settings.json", rules),
        ];
        for tool in [
            "Bash",
            "Monitor",
            "Edit",
            "Write",
            "NotebookEdit",
            "mcp__gh__merge",
            "mcp__studio__x",
        ] {
            assert_eq!(wish(&files, tool), Some(AskedBy::Rule), "{tool}");
        }
        for tool in [
            "PowerShell",
            "Read",
            "Grep",
            "WebFetch",
            "mcp__studios__x",
            "mcp__g",
            "",
        ] {
            assert_eq!(wish(&files, tool), None, "{tool}");
        }
        assert_eq!(wish(&files[..3], "Read"), None);
        let key = r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true}}"#;
        let closed = [file("closed.json", key)];
        assert_eq!(wish(&closed, "Bash"), Some(AskedBy::Folders));
        let open = [file("open.json", &key.replace("true", "false"))];
        assert_eq!(wish(&open, "Bash"), None);
        assert!(names_tool("Read", "Grep") && names_tool("*", "Bash"));
    }

    #[test]
    fn parses_model_and_effort_from_settings() {
        let s = parse_settings(r#"{"model":"claude-fable-5[1m]","effortLevel":"xhigh"}"#);
        assert_eq!(s.model.as_deref(), Some("claude-fable-5[1m]"));
        assert_eq!(s.effort.as_deref(), Some("xhigh"));
        assert_eq!(s.always_thinking_enabled, None);
        assert_eq!(parse_settings("{}"), UserSettings::default());
        assert_eq!(parse_settings("not json"), UserSettings::default());
    }

    #[test]
    fn always_thinking_enabled_is_a_tolerant_machine_default() {
        assert_eq!(
            parse_settings(r#"{"alwaysThinkingEnabled":false}"#).always_thinking_enabled,
            Some(false)
        );
        assert_eq!(
            parse_settings(r#"{"alwaysThinkingEnabled":true}"#).always_thinking_enabled,
            Some(true)
        );
        // A drifted type reads as absent.
        assert_eq!(
            parse_settings(r#"{"alwaysThinkingEnabled":"no"}"#).always_thinking_enabled,
            None
        );
        let dir = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(dir.path());
        assert_eq!(always_thinking_enabled(&home), None, "no settings.json");
        std::fs::write(home.user_settings(), r#"{"alwaysThinkingEnabled":false}"#).unwrap();
        assert_eq!(always_thinking_enabled(&home), Some(false));
    }

    #[test]
    fn parses_account_model_cache() {
        let cached = parse_model_cache(
            r#"{"additionalModelOptionsCache":[{"value":"claude-fable-5[1m]","label":"Fable","description":"1M context"},
                {"value":"cc-update-required-1","label":"Opus 5.6 (disabled)","description":"Update to 2.1.354+ to use Opus 5.6","disabled":true}],"modelAccessCache":[]}"#,
        );
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].value, "claude-fable-5[1m]");
        assert_eq!(cached[0].description.as_deref(), Some("1M context"));
        assert!(parse_model_cache("[]").is_empty());
    }

    #[test]
    fn merges_builtins_cache_and_current_selection() {
        let cached = vec![ModelOption {
            value: "claude-fable-5[1m]".into(),
            label: "Fable · 1M".into(),
            ..Default::default()
        }];
        let models = merge_models(builtin_models(), &Some("my-custom-model".into()), cached);
        let values: Vec<&str> = models.iter().map(|m| m.value.as_str()).collect();
        assert!(values.contains(&"fable"));
        assert!(values.contains(&"claude-fable-5[1m]"));
        assert!(values.contains(&"my-custom-model"));
        // no duplicate when current is already offered
        let models = merge_models(builtin_models(), &Some("opus".into()), Vec::new());
        assert_eq!(models.iter().filter(|m| m.value == "opus").count(), 1);
    }

    #[test]
    fn what_claude_code_lists_is_offered_by_its_full_ids() {
        let dir = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(dir.path());
        std::fs::write(home.user_settings(), r#"{"model":"claude-opus-4-1"}"#).unwrap();
        let list = Catalog::parse(
            &serde_json::json!({ "models": [
                { "value": "default", "resolvedModel": "claude-opus-5-6", "displayName": "Default" },
                { "value": "opus", "resolvedModel": "claude-opus-5-6", "displayName": "Opus 5.6",
                  "description": "For complex work", "supportedEffortLevels": ["low", "high"] },
                { "value": "claude-opus-4-6", "displayName": "Opus 4.6", "overflow": true },
                { "value": "claude-haiku-5-5", "displayName": "Haiku 5.5" }
            ] }),
            1,
        );
        let d = read_launch_defaults(&home, list.as_ref());
        let shown: Vec<(&str, &str, bool)> = d
            .models
            .iter()
            .map(|m| (m.value.as_str(), m.label.as_str(), m.older))
            .collect();
        assert_eq!(
            shown,
            [
                ("opus", "Opus", false),
                ("haiku", "Haiku", false),
                ("claude-opus-5-6", "Opus 5.6", false),
                ("claude-haiku-5-5", "Haiku 5.5", false),
                ("claude-opus-4-6", "Opus 4.6", true),
                // What the settings name stays choosable, listed or not.
                ("claude-opus-4-1", "claude-opus-4-1", false),
            ]
        );
        assert_eq!(d.models[0].newest.as_deref(), Some("claude-opus-5-6"));
        assert_eq!(
            d.models[0].efforts.as_deref(),
            Some(&["low".to_string(), "high".into()][..])
        );
        assert_eq!(d.models[1].efforts.as_deref(), Some(&[][..]), "no levels");
        assert_eq!(d.models[5].efforts, None, "nobody said");
        assert!(d.models_read);
        assert_eq!(d.usual.as_deref(), Some("claude-opus-5-6"));
        // Without a list only the names every version takes, never an id. (A
        // home with its own `.claude.json`: never this computer's.)
        let none = ClaudeHome::for_account_dir(dir.path().join("none"));
        let d = read_launch_defaults(&none, None);
        let names: Vec<&str> = d.models.iter().map(|m| m.value.as_str()).collect();
        assert_eq!(names, ["fable", "opus", "sonnet", "haiku"]);
        assert!(!d.models_read && d.usual.is_none());
    }
}
