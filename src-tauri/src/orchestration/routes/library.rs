//! The templates: the library, its saves and their earlier versions.

use super::*;

pub(super) fn template_from(body: Value) -> ApiResult<Template> {
    let mut v = body.get("template").cloned().unwrap_or(body);
    let Some(o) = v.as_object_mut() else {
        return Err(ApiError::unprocessable(
            "invalid_template",
            "A template is a JSON object.",
        ));
    };
    // The list's own fields, which an editor may send back with what it
    // read: never kept with the template (a stale count would make a save
    // that changes nothing look changed).
    for listed in ["builtin", "report", "revisions"] {
        o.remove(listed);
    }
    serde_json::from_value(v)
        .map_err(|e| ApiError::unprocessable("invalid_template", format!("Not a template: {e}")))
}

/// What a template's roles and checks name of the paired computers: a
/// warning for each computer no pairing matches (a start refuses them).
fn machine_warnings(state: &AppState, t: &Template) -> Vec<templates::Issue> {
    templates::machine_warnings(
        t,
        &|spec| crate::machines::work::roles::spec_warning(state, spec),
        &|spec| computers::warning(state, spec),
    )
}

/// `GET /api/team-templates` → `{templates: [{…template, builtin, report}]}`.
pub async fn list_templates(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut all = state.teams.templates.all();
    for e in &mut all {
        let extra = machine_warnings(&state, &e.template);
        e.report.warnings.extend(extra);
    }
    Json(json!({ "templates": all }))
}

/// `POST /api/team-templates/validate` (a template) → `{ok, errors,
/// warnings}`: what saving it would say, without saving.
pub async fn validate_template(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Body(body): Body<Value>,
) -> Json<Value> {
    match template_from(body) {
        Ok(t) => {
            let mut r = templates::validate(&t);
            r.warnings.extend(machine_warnings(&state, &t));
            Json(json!({ "ok": r.ok(), "errors": r.errors, "warnings": r.warnings }))
        }
        Err(e) => Json(json!({
            "ok": false,
            "errors": [{ "path": "", "message": e.message }],
            "warnings": [],
        })),
    }
}

/// `POST /api/team-templates` (a template, or `{template, proposal}`) →
/// `201` the template. A proposal it names (`proposal`: the import sheet
/// read the template from it) goes once the template is saved.
pub async fn create_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Body(mut body): Body<Value>,
) -> ApiResult<Response> {
    let proposal = body
        .as_object_mut()
        .and_then(|o| o.remove("proposal"))
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|p| super::super::proposals::is_proposal_id(p));
    let t = template_from(body)?;
    let saved = state
        .teams
        .templates
        .save(t, true)
        .map_err(template_error)?;
    let from = proposal.filter(|p| state.teams.proposals.remove(p));
    let mut detail = json!({ "template": saved.id });
    if let Some(p) = &from {
        detail["proposal"] = json!(p);
    }
    audit(&state, &ctx, "team.template.create", detail);
    note_device_action(
        &state,
        &ctx,
        &format!("added the team template {:?}", saved.name),
    );
    super::super::delegation::publish_templates(&state);
    if from.is_some() {
        super::super::proposals::publish(&state);
    }
    Ok((StatusCode::CREATED, Json(saved)).into_response())
}

/// `PUT /api/team-templates/{id}` (a template) → the template.
pub async fn put_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<Value>,
) -> ApiResult<Json<Template>> {
    let t = template_from(body)?;
    if t.id != id {
        return Err(ApiError::unprocessable(
            "template_id_mismatch",
            "The template's id is the one in the address (duplicate it to change the id).",
        ));
    }
    let saved = state
        .teams
        .templates
        .save(t, false)
        .map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.update",
        json!({ "template": saved.id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("changed the team template {:?}", saved.name),
    );
    super::super::delegation::publish_templates(&state);
    Ok(Json(saved))
}

/// `DELETE /api/team-templates/{id}` → `204`.
pub async fn delete_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    state.teams.templates.remove(&id).map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.delete",
        json!({ "template": id }),
    );
    note_device_action(&state, &ctx, &format!("removed the team template {id:?}"));
    super::super::delegation::publish_templates(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/team-templates/{id}/revisions` → `{revisions: [{n, savedAt,
/// replacedAt, name, roles}]}`, the newest first: the versions its saves
/// replaced (a built-in has none).
pub async fn list_revisions(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let all = state
        .teams
        .templates
        .revisions(&id)
        .map_err(template_error)?;
    let rows: Vec<Value> = all
        .iter()
        .map(|r| {
            json!({
                "n": r.n,
                "savedAt": r.saved_at,
                "replacedAt": r.replaced_at,
                "name": r.value.name,
                "roles": r.value.roles.len(),
            })
        })
        .collect();
    Ok(Json(json!({ "revisions": rows })))
}

/// `GET /api/team-templates/{id}/revisions/{n}` → `{n, savedAt, replacedAt,
/// template, report}`: one earlier version whole, and what validation says
/// of it now.
pub async fn get_revision(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> ApiResult<Json<Value>> {
    let r = state
        .teams
        .templates
        .revision(&id, n)
        .map_err(template_error)?;
    let mut report = templates::validate(&r.value);
    report.warnings.extend(machine_warnings(&state, &r.value));
    Ok(Json(json!({
        "n": r.n,
        "savedAt": r.saved_at,
        "replacedAt": r.replaced_at,
        "template": r.value,
        "report": report,
    })))
}

/// `POST /api/team-templates/{id}/revisions/{n}/restore` → the template:
/// that version saved as the newest, as a save is (validated; the version
/// it replaces kept in its turn).
pub async fn restore_revision(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> ApiResult<Json<Template>> {
    let saved = state
        .teams
        .templates
        .restore(&id, n)
        .map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.restore",
        json!({ "template": saved.id, "revision": n }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "brought back version {n} of the team template {:?}",
            saved.name
        ),
    );
    super::super::delegation::publish_templates(&state);
    Ok(Json(saved))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DuplicateBody {
    pub name: Option<String>,
}

/// `POST /api/team-templates/{id}/duplicate {name?}` → `201` the copy.
pub async fn duplicate_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<DuplicateBody>,
) -> ApiResult<Response> {
    let copy = state
        .teams
        .templates
        .duplicate(&id, body.name.as_deref())
        .map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.create",
        json!({ "template": copy.id, "from": id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("duplicated the team template {id:?}"),
    );
    super::super::delegation::publish_templates(&state);
    Ok((StatusCode::CREATED, Json(copy)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_template_keeps_none_of_the_lists_own_fields() {
        let listed = json!({
            "id": "mine", "name": "Mine", "roles": [], "builtin": false,
            "report": {"errors": [], "warnings": []}, "revisions": 3, "notes": "kept",
        });
        for body in [listed.clone(), json!({ "template": listed })] {
            let t = template_from(body).expect("a template");
            assert_eq!(t.id, "mine");
            let back = serde_json::to_value(&t).unwrap();
            for field in ["builtin", "report", "revisions"] {
                assert!(back.get(field).is_none(), "{field} kept: {back}");
            }
            // A field of the template's own that this version does not know
            // is kept, as ever.
            assert_eq!(back["notes"], "kept");
        }
        assert!(template_from(json!([1])).is_err());
    }
}
