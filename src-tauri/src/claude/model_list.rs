//! The models an account can choose, as Claude Code itself lists them.
//!
//! Claude Code names them in its answer to `initialize`, which comes as a
//! process starts and before any message, so that asking costs no tokens
//! (verified on CLI 2.1.358: each with its full id, its name, the efforts it
//! takes, and whether it is an older one). They are the signed-in account's:
//! no API key, and no list of ours that ages. (Anthropic's own `GET
//! /v1/models` needs an API key, and names what the API serves, not what a
//! plan offers.)
//!
//! Every session Mother Claude starts brings the list along
//! ([`learn`]). Where none did yet, or long ago, a short-lived helper
//! is asked, the one that reads the plan usage (`super::usage::ask_start`):
//! never in tests, which name nothing real.
//!
//! Besides a model there is the *newest of its kind* ("opus"): a name Claude
//! Code resolves itself, which goes on to mean the next Opus. The ones it
//! lists are offered, and those Mother Claude's own rules go by
//! (`orchestration::policy::ALIASES`) whose kind it lists.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use super::usage;
use crate::orchestration::policy::{family, ALIASES};
use crate::state::AppState;

/// A list is good this long; an older one is still offered while a new one is
/// asked for.
const FRESH_MS: i64 = 6 * 60 * 60_000;
/// How long a form waits for a first list.
const FIRST_WAIT: Duration = Duration::from_secs(10);
/// A helper that could not say is not asked again for this long.
const RETRY_MS: i64 = 60_000;
/// Longer lists, names and descriptions are cut.
const MAX_MODELS: usize = 100;
const TEXT_MAX: usize = 200;

/// A model Claude Code offers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    /// Its full id (`claude-opus-5-6`).
    pub id: String,
    /// Its name ("Opus 5.6").
    pub name: String,
    pub description: String,
    /// The efforts it takes; none: it has no effort levels.
    pub efforts: Vec<String>,
    /// An older generation, which Claude Code lists last.
    pub older: bool,
}

/// What Claude Code said of an account's models.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub models: Vec<Model>,
    /// The names that always mean the newest of their kind, and which model
    /// each is now.
    pub newest: Vec<(String, String)>,
    /// The model it runs when none is named.
    pub usual: Option<String>,
    /// Its entries as it wrote them (the Agent SDK's `ModelInfo`).
    pub raw: Vec<Value>,
    pub version: Option<String>,
    /// Who was signed in then ([`super::usage::email_key`]).
    pub who: Option<u64>,
    /// When it said so (epoch ms).
    pub at: i64,
}

impl Catalog {
    /// The list in Claude Code's answer to `initialize`; `None`: it names no
    /// model.
    pub fn parse(answer: &Value, now: i64) -> Option<Self> {
        let raw: Vec<Value> = answer
            .get("models")?
            .as_array()?
            .iter()
            .take(MAX_MODELS)
            .cloned()
            .collect();
        let mut out = Self {
            version: text(answer, "claude_code_version"),
            at: now,
            ..Default::default()
        };
        for m in &raw {
            let Some(value) = text(m, "value").filter(|v| is_name(v)) else {
                continue;
            };
            let id = text(m, "resolvedModel").filter(|id| is_name(id));
            let id = id.unwrap_or_else(|| value.clone());
            let usual = value == "default";
            if usual {
                out.usual = Some(id.clone());
            } else if value != id && !out.newest.iter().any(|(name, _)| *name == value) {
                out.newest.push((value.clone(), id.clone()));
            }
            // (An entry that names no model but itself is one of the names.)
            if id == "default" {
                continue;
            }
            let name = match usual {
                // "Default (recommended)": which one is in what it says.
                true => None,
                false => text(m, "displayName"),
            };
            let known = out.models.iter().position(|x| x.id == id);
            let at = known.unwrap_or_else(|| {
                out.models.push(Model {
                    id: id.clone(),
                    name: id.clone(),
                    ..Default::default()
                });
                out.models.len() - 1
            });
            let entry = &mut out.models[at];
            if let Some(name) = name {
                entry.name = name;
                entry.description = text(m, "description").unwrap_or_default();
            }
            if entry.efforts.is_empty() {
                entry.efforts = efforts_of(m);
            }
            if known.is_none() {
                entry.older = m.get("overflow").and_then(Value::as_bool) == Some(true);
            }
        }
        if out.models.is_empty() {
            return None;
        }
        // The kinds our rules go by, whose newest it has under its id alone.
        for name in ALIASES {
            let of = |m: &&Model| family(&m.id) == Some(name);
            let newest = out.models.iter().filter(|m| !m.older).find(of);
            let new = |m: &&Model| m.id != *name && !out.newest.iter().any(|(n, _)| n == name);
            if let Some(m) = newest.filter(new) {
                out.newest.push((name.to_string(), m.id.clone()));
            }
        }
        let place = |id: &str| out.models.iter().position(|m| m.id == id);
        let mut newest = std::mem::take(&mut out.newest);
        newest.sort_by_key(|(_, id)| place(id));
        out.newest = newest;
        out.raw = raw;
        Some(out)
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }
}

/// A name a session may be started with: what [`super::owned::validate_model`]
/// lets through.
fn is_name(v: &str) -> bool {
    super::owned::validate_model(v).is_ok_and(|same| same == v)
}

fn text(v: &Value, key: &str) -> Option<String> {
    let t = v.get(key)?.as_str()?.trim();
    (!t.is_empty()).then(|| t.chars().take(TEXT_MAX).collect())
}

/// The efforts an entry says its model takes, as Mother Claude names them.
fn efforts_of(m: &Value) -> Vec<String> {
    let named = m.get("supportedEffortLevels").and_then(Value::as_array);
    let named = named.into_iter().flatten().filter_map(Value::as_str);
    named
        .filter(|e| super::owned::EFFORT_LEVELS.contains(e))
        .map(str::to_string)
        .collect()
}

/// What is known of each account's models.
#[derive(Debug, Default)]
pub struct Models {
    known: Mutex<HashMap<String, Catalog>>,
    /// When a helper last could not say, for each account.
    failed: Mutex<HashMap<String, i64>>,
    /// One is asked at a time.
    asking: tokio::sync::Mutex<()>,
    /// The installed Claude Code may be asked.
    real: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Models {
    /// The app itself runs: a helper may ask the installed Claude Code.
    pub fn enable_for_real(&self) {
        self.real.store(true, Ordering::Relaxed);
    }

    /// Keep the list a process of `account` named as it started, `who` being
    /// signed in.
    fn keep(&self, account: &str, answer: &Value, who: Option<u64>) {
        if let Some(mut c) = Catalog::parse(answer, now_ms()) {
            c.who = who;
            lock(&self.known).insert(account.to_string(), c);
            lock(&self.failed).remove(account);
        }
    }

    /// What is known of `account`'s models, however old.
    pub fn known(&self, account: &str) -> Option<Catalog> {
        lock(&self.known).get(account).cloned()
    }

    /// `account` is gone.
    pub fn forget(&self, account: &str) {
        lock(&self.known).remove(account);
        lock(&self.failed).remove(account);
    }

    fn may_ask(&self, account: &str) -> bool {
        let failed = lock(&self.failed).get(account).copied();
        self.real.load(Ordering::Relaxed) && failed.is_none_or(|at| now_ms() - at >= RETRY_MS)
    }
}

/// Who is signed in under `account`, as its last check found.
async fn signed_in(state: &AppState, account: &str) -> Option<u64> {
    let auth = usage::auth_of(state, account).await;
    auth.email.as_deref().and_then(usage::email_key)
}

/// Keep the list a process of `account` named in its answer to `initialize`.
pub async fn learn(state: &AppState, account: &str, answer: &Value) {
    let who = signed_in(state, account).await;
    state.model_list.keep(account, answer, who);
}

/// `account`'s models: what is known of them, asked again in the background
/// when that is old; the first time Claude Code is waited for. `None`: it
/// could not say.
pub async fn list(state: &AppState, account: &str) -> Option<Catalog> {
    let models = &state.model_list;
    let who = signed_in(state, account).await;
    // Whoever signed in since has a plan of their own.
    let theirs = |c: &Catalog| c.who == who;
    let known = models.known(account).filter(theirs);
    let fresh = known.as_ref().is_some_and(|c| now_ms() - c.at < FRESH_MS);
    let status = state.accounts.runtime.status(account);
    let signed_out = status.auth.is_some_and(|a| !a.logged_in);
    if fresh || signed_out || !models.may_ask(account) {
        return known;
    }
    let (st, id) = (state.clone(), account.to_string());
    // (Asked to its end, also when who asked goes away.)
    let asked = tokio::spawn(async move { ask(&st, &id).await });
    if known.is_some() {
        return known;
    }
    let _ = tokio::time::timeout(FIRST_WAIT, asked).await;
    models.known(account).filter(theirs)
}

/// Ask the installed Claude Code, once for everybody who wants to know.
async fn ask(state: &AppState, account: &str) {
    let since = now_ms();
    let _one = state.model_list.asking.lock().await;
    // Another one asked meanwhile.
    let at = state.model_list.known(account).map(|c| c.at);
    if at.is_some_and(|at| at >= since) || !state.model_list.may_ask(account) {
        return;
    }
    match usage::ask_start(state, account).await {
        // (Kept as every helper's is.)
        Ok(_) => {}
        Err(e) => {
            tracing::info!(account, error = %e, "the models Claude Code offers could not be read")
        }
    }
    if state.model_list.known(account).is_none_or(|c| c.at < since) {
        lock(&state.model_list.failed).insert(account.to_string(), now_ms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What CLI 2.1.358 answers, cut to what is read.
    fn answer() -> Value {
        let efforts = ["low", "medium", "high", "xhigh", "max"];
        json!({
            "claude_code_version": "2.1.358",
            "models": [
                { "value": "default", "resolvedModel": "claude-opus-5-6",
                  "displayName": "Default (recommended)", "description": "Opus 5.6 · For complex work",
                  "supportedEffortLevels": efforts },
                { "value": "opus", "resolvedModel": "claude-opus-5-6", "displayName": "Opus 5.6",
                  "description": "For complex work", "supportedEffortLevels": efforts },
                { "value": "claude-fable-5-2", "resolvedModel": "claude-fable-5-2",
                  "displayName": "Fable 5.2", "description": "For your toughest challenges",
                  "supportedEffortLevels": efforts },
                { "value": "sonnet", "resolvedModel": "claude-sonnet-5-6",
                  "displayName": "Sonnet 5.6", "supportedEffortLevels": efforts },
                { "value": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5",
                  "overflow": true },
                { "value": "claude-opus-4-6", "resolvedModel": "claude-opus-4-6",
                  "displayName": "Opus 4.6", "overflow": true,
                  "supportedEffortLevels": ["low", "medium", "high", "max", "beyond"] },
                { "value": "--danger", "displayName": "No name" },
                { "displayName": "Nor this" }
            ]
        })
    }

    #[test]
    fn claude_codes_own_list_names_each_model_once_by_its_full_id() {
        let c = Catalog::parse(&answer(), 7).unwrap();
        let ids: Vec<&str> = c.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "claude-opus-5-6",
                "claude-fable-5-2",
                "claude-sonnet-5-6",
                "claude-haiku-4-5-20251001",
                "claude-opus-4-6"
            ]
        );
        assert_eq!(c.usual.as_deref(), Some("claude-opus-5-6"));
        assert_eq!((c.version.as_deref(), c.at), (Some("2.1.358"), 7));
        // Its own name, not the default entry's.
        let opus = c.model("claude-opus-5-6").unwrap();
        assert_eq!(
            (opus.name.as_str(), opus.description.as_str(), opus.older),
            ("Opus 5.6", "For complex work", false)
        );
        assert_eq!(opus.efforts.len(), 5);
        // What it does not take is left out; one without levels has none.
        let old = c.model("claude-opus-4-6").unwrap();
        assert_eq!(old.efforts, ["low", "medium", "high", "max"]);
        assert!(old.older);
        assert!(c
            .model("claude-haiku-4-5-20251001")
            .unwrap()
            .efforts
            .is_empty());
        // The newest of a kind: the names it lists, and the ones our rules go
        // by. (Haiku's only one is an older generation: none is the newest.)
        let newest: Vec<(&str, &str)> = c
            .newest
            .iter()
            .map(|(n, id)| (n.as_str(), id.as_str()))
            .collect();
        assert_eq!(
            newest,
            [
                ("opus", "claude-opus-5-6"),
                ("fable", "claude-fable-5-2"),
                ("sonnet", "claude-sonnet-5-6")
            ]
        );
        assert_eq!(Catalog::parse(&json!({ "models": [] }), 1), None);
        assert_eq!(Catalog::parse(&json!({}), 1), None);
        assert_eq!(Catalog::parse(&json!({ "models": "none" }), 1), None);
    }

    #[test]
    fn a_default_that_is_no_other_entry_is_a_model_too() {
        let c = Catalog::parse(
            &json!({ "models": [
                { "value": "default", "resolvedModel": "claude-opus-5-6",
                  "displayName": "Default (recommended)" },
                { "value": "haiku", "displayName": "Haiku" }
            ] }),
            1,
        )
        .unwrap();
        assert_eq!(c.models[0].name, "claude-opus-5-6");
        assert_eq!(c.models[1].id, "haiku", "an older Claude Code names no id");
        assert_eq!(c.newest[0].0, "opus");
    }

    #[test]
    fn each_accounts_list_is_its_own() {
        let m = Models::default();
        let haiku = json!({ "models": [{ "value": "claude-haiku-5-5" }] });
        m.keep("default", &answer(), Some(1));
        m.keep("acc_1", &haiku, None);
        m.keep("acc_1", &json!({ "models": [] }), Some(2));
        assert_eq!(m.known("default").unwrap().models.len(), 5);
        assert_eq!(m.known("default").unwrap().who, Some(1));
        assert_eq!(m.known("acc_1").unwrap().models.len(), 1, "kept");
        m.forget("acc_1");
        assert_eq!(m.known("acc_1"), None);
        // No test asks the installed Claude Code.
        assert!(!m.may_ask("default"));
    }
}
