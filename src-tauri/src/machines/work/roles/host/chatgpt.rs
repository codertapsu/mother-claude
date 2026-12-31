//! A role ChatGPT runs here for a team of another computer
//! ([`CHATGPT`](crate::machines::work::roles::CHATGPT)): a conversation of
//! this computer's own ChatGPT in the role's folder, which changes nothing
//! by itself (`orchestration::guard::chatgpt_asks` answers what it asks, by
//! the role's rule here). It takes this computer's `control` grant, as any
//! conversation another computer starts here does, and no account of
//! Claude's.

use super::*;
use crate::claude::accounts::DEFAULT_ID;
use crate::claude::model::Assistant;
use crate::orchestration::launcher::chatgpt::{self as role, Opened};

/// The account a role's session runs under here, and its name: for ChatGPT
/// none of these (the Default's settings say which folders are trusted).
pub(super) fn account(
    state: &AppState,
    assistant: Option<Assistant>,
    ask: &AccountAsk,
) -> ApiResult<(String, String)> {
    match assistant {
        Some(_) => Ok((DEFAULT_ID.to_string(), String::new())),
        None => task_account(state, ask),
    }
}

/// What a role ChatGPT runs with `model` waits for here: its plan, that model's
/// own limit, its sign-in, the switch that turns it on. `None`: nothing, or Claude
/// runs it.
pub(super) async fn waits(
    state: &AppState,
    assistant: Option<Assistant>,
    model: &str,
) -> Option<String> {
    assistant?;
    match elsewhere::why_not_here(state).await {
        None => elsewhere::used_up_here(state, Some(model)),
        why => why,
    }
}

/// The role's conversation, open here and told what the role is, with
/// nothing said in it yet: its last one when that is here (`before`), else a
/// new one.
pub(super) async fn open(
    state: &AppState,
    r: &HostedRecord,
    spec: &RoleSpec,
    folder: &str,
    before: Option<&str>,
) -> ApiResult<Opened> {
    let ours = |id: &&str| {
        let had = r.session.iter().chain(&r.previous).any(|s| s == id);
        had && state.chatgpt.threads.has(id)
    };
    let choice = ModelChoice::new(&spec.model, spec.effort.as_deref());
    role::open(
        state,
        before.filter(ours),
        &spec.session_name,
        folder.to_string(),
        spec.charter.clone(),
        &choice,
    )
    .await
}
