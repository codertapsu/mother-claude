//! The models ChatGPT offers this person (`model/list`), with the efforts
//! each takes. Asked again after a while: the list is the plan's.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use serde_json::{json, Value};

use super::rpc::RpcError;
use crate::state::AppState;

/// The list is good this long.
const FRESH_MS: i64 = 30 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Effort {
    pub id: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub efforts: Vec<Effort>,
    pub default_effort: String,
    /// The one Codex takes when none is named.
    pub is_default: bool,
    /// It can look at pictures.
    pub sees_pictures: bool,
}

#[derive(Debug, Default)]
pub struct Models {
    known: Mutex<(i64, Vec<Model>)>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Models {
    /// Each known model's name by its id.
    pub fn names(&self) -> HashMap<String, String> {
        lock(&self.known)
            .1
            .iter()
            .map(|m| (m.id.clone(), m.name.clone()))
            .collect()
    }

    /// Whether a model takes an effort, as far as it is known here.
    pub fn takes(&self, model: &str, effort: &str) -> bool {
        lock(&self.known)
            .1
            .iter()
            .find(|m| m.id == model)
            .is_none_or(|m| m.efforts.is_empty() || m.efforts.iter().any(|e| e.id == effort))
    }

    /// The effort a model uses when none is chosen.
    pub fn usual_effort(&self, model: &str) -> Option<String> {
        let known = lock(&self.known);
        let usual = known
            .1
            .iter()
            .find(|m| m.id == model)?
            .default_effort
            .clone();
        Some(usual).filter(|e| !e.is_empty())
    }

    pub fn clear(&self) {
        *lock(&self.known) = (0, Vec::new());
    }
}

fn parse(answer: &Value) -> Vec<Model> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    answer
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| m.get("hidden").and_then(Value::as_bool) != Some(true))
        .filter_map(|m| {
            let id = text(m, "id");
            crate::claude::owned::validate_model(&id).ok()?;
            let name = text(m, "displayName");
            Some(Model {
                name: if name.is_empty() { id.clone() } else { name },
                description: text(m, "description"),
                efforts: m
                    .get("supportedReasoningEfforts")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|e| {
                        let id = super::threads::check_effort(&text(e, "reasoningEffort")).ok()?;
                        Some(Effort {
                            id,
                            description: text(e, "description"),
                        })
                    })
                    .collect(),
                default_effort: text(m, "defaultReasoningEffort"),
                is_default: m.get("isDefault").and_then(Value::as_bool) == Some(true),
                sees_pictures: m
                    .get("inputModalities")
                    .and_then(Value::as_array)
                    .is_some_and(|i| i.iter().any(|v| v == "image")),
                id,
            })
        })
        .collect()
}

/// The models, asked for when what is known is old.
pub async fn list(state: &AppState) -> Result<Vec<Model>, RpcError> {
    {
        let known = lock(&state.chatgpt.models.known);
        if !known.1.is_empty() && now_ms() - known.0 < FRESH_MS {
            return Ok(known.1.clone());
        }
    }
    let answer = state
        .chatgpt
        .rpc
        .call(state, "model/list", json!({ "limit": 100 }))
        .await?;
    let models = parse(&answer);
    *lock(&state.chatgpt.models.known) = (now_ms(), models.clone());
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_and_unnamed_ones_are_left_out() {
        let models = parse(&json!({ "data": [
            { "id": "gpt-6.3-astra", "displayName": "GPT-6.3-Astra", "description": "Best",
              "supportedReasoningEfforts": [
                { "reasoningEffort": "low", "description": "Fast" }, { "reasoningEffort": "B A D" } ],
              "defaultReasoningEffort": "low", "inputModalities": ["text", "image"], "isDefault": true },
            { "id": "gpt-x", "hidden": true },
            { "id": "--flag" },
            { "displayName": "no id" },
        ] }));
        assert_eq!(models.len(), 1);
        let m = &models[0];
        assert_eq!(
            (m.name.as_str(), m.is_default, m.sees_pictures),
            ("GPT-6.3-Astra", true, true)
        );
        assert_eq!(m.efforts.len(), 1);
        assert!(parse(&json!({})).is_empty());
    }
}
