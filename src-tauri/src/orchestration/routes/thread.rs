//! The team's thread.

use super::*;

/// `GET /api/teams/{id}/messages` → `{messages: [Message]}`: what the
/// team's roles and the user wrote to each other, oldest first (the last
/// 200).
pub async fn list_messages(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    Ok(Json(
        json!({ "messages": state.teams.threads.messages(&team.id) }),
    ))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MessageBody {
    /// A role's id, `lead`, or `all`.
    pub to: String,
    pub text: String,
    /// The task it is about.
    pub task: Option<u64>,
}

/// `POST /api/teams/{id}/messages {to, text, task?}` → `201 {message,
/// delivered, waiting?, skipped?}`: the user writes to a role, to the lead
/// or to every role. A role that runs without permission prompts takes it
/// only from a caller with the dangerous right; to every role, such roles
/// are left out and named in `skipped`.
pub async fn post_message(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<MessageBody>,
) -> ApiResult<Response> {
    use super::super::delegation::{Author, SendError};
    let team = team_of(&state, &id)?;
    let from = Author::User(who(&state, &ctx));
    let sent = super::super::delegation::message(
        &state,
        &team,
        &from,
        &body.to,
        &body.text,
        body.task,
        ctx.may_dangerous(),
    )
    .await
    .map_err(|e| match &e {
        SendError::Stopped => ApiError::conflict("team_stopped", e.to_string()),
        SendError::Invalid(_) => ApiError::unprocessable("invalid_message", e.to_string()),
        SendError::Denied(_) => ApiError::forbidden("denied", e.to_string()),
        SendError::Dangerous(_) => ApiError::dangerous_blocked(e.to_string()),
        SendError::TooMany(secs) => ApiError::too_many_requests(*secs, e.to_string()),
    })?;
    if !sent.ungated.is_empty() {
        ctx.note_dangerous("Writing to a team role that runs without permission prompts");
    }
    // The text stays out of the audit: its SHA-256 only.
    audit(
        &state,
        &ctx,
        "team.message",
        json!({
            "team": id,
            "to": sent.message.to,
            "task": sent.message.task,
            "message": sent.message.id,
            "textSha256": crate::claude::secrets::sha256_hex(sent.message.text.as_bytes()),
            "delivered": sent.delivered,
            "waiting": sent.waiting.iter().map(|w| w.role.clone()).collect::<Vec<_>>(),
        }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("wrote in the thread of the team on {}", team.label),
    );
    Ok((StatusCode::CREATED, Json(sent)).into_response())
}
