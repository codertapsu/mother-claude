//! `image_create`: a picture from ChatGPT for a Claude session, saved into
//! the folder the session works in: made by this computer's ChatGPT
//! (`chatgpt::draw`), or by that of a paired one (`chatgpt::elsewhere`).
//!
//! What it describes, and the pictures it shows, go to OpenAI: approved as
//! what else goes from a Claude session to ChatGPT is ([`approve`]: a card,
//! or a permission that says *between Claude and ChatGPT*). References are
//! files the session could upload to a page (`extension::upload`: its own
//! folder's, never one that usually holds secrets), and pictures by their
//! first bytes. A role of a team saves only where its role may write
//! (`orchestration::guard`).

use std::path::Path;

use base64::Engine as _;
use serde_json::{json, Value};

use super::approve::{self, Action, Card};
use super::target::{self, Me};
use crate::chatgpt::{draw, elsewhere, images};
use crate::claude::model::{Assistant, ImageInput};
use crate::extension::upload;
use crate::mcp::ToolError;
use crate::state::AppState;

/// References at most.
pub(super) const REFERENCES_MAX: usize = 4;
/// Where it is saved unless asked otherwise, inside the session's folder.
const FOLDER: &str = "pictures";

pub(super) struct Args {
    pub prompt: String,
    pub references: Vec<String>,
    pub folder: Option<String>,
    pub name: Option<String>,
    /// Whose ChatGPT makes it: a computer's name or id.
    pub computer: Option<String>,
}

/// The pictures to show ChatGPT: their names and what is sent.
fn references(
    state: &AppState,
    cwd: &str,
    paths: &[String],
) -> Result<(Vec<String>, Vec<ImageInput>), ToolError> {
    if paths.is_empty() {
        return Ok(Default::default());
    }
    let files = upload::check(state, Some(cwd), paths)?;
    let mut names = Vec::new();
    let mut shown = Vec::new();
    for file in &files {
        let no = |why: &str| ToolError::new("invalid_reference", format!("{} {why}", file.name));
        if file.size > upload::MAX_BYTES {
            return Err(no("is larger than 5 MB: make a smaller copy first."));
        }
        let read = upload::read(std::slice::from_ref(file))?;
        let data = read
            .first()
            .and_then(|f| f.get("data"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let media_type = base64::engine::general_purpose::STANDARD
            .decode(&data)
            .ok()
            .and_then(|b| crate::claude::uievents::sniff_image(&b))
            .ok_or_else(|| no("is not a PNG, JPEG, GIF or WebP picture."))?;
        names.push(file.name.clone());
        shown.push(ImageInput {
            media_type: media_type.into(),
            data,
        });
    }
    Ok((names, shown))
}

/// Whether the session's role may write there (a role of a team only).
fn may_write(state: &AppState, me: &Me, cwd: &str, folder: &str) -> Result<(), ToolError> {
    let file = Path::new(cwd).join(folder).join("picture.png");
    let input = json!({ "file_path": file.to_string_lossy() });
    match crate::orchestration::guard::decide(state, &me.session, "Write", &input, Some(cwd)) {
        Some(why) => Err(ToolError::new("not_yours", why)),
        None => Ok(()),
    }
}

/// `image_create`.
pub(super) async fn create(state: &AppState, me: &Me, a: Args) -> Result<Value, ToolError> {
    me.may_use_chatgpt()?;
    let named = a
        .computer
        .as_deref()
        .map(|c| target::place_for(state, me, c))
        .transpose()?;
    let place = elsewhere::find(state, named, elsewhere::Use::Picture).await?;
    let cwd = me.folder.clone().ok_or_else(|| {
        ToolError::new(
            "no_folder",
            "Mother Claude does not know this session's folder, so it cannot save a picture there.",
        )
    })?;
    let folder = a.folder.unwrap_or_else(|| FOLDER.into());
    images::inside(&folder).map_err(|e| ToolError::new(e.code, e.message))?;
    may_write(state, me, &cwd, &folder)?;
    let (st, dir, paths) = (state.clone(), cwd.clone(), a.references);
    let (names, shown) = tokio::task::spawn_blocking(move || references(&st, &dir, &paths))
        .await
        .map_err(|e| ToolError::new("internal", e.to_string()))??;
    // The card names what leaves with the words.
    let told = match names.as_slice() {
        [] => a.prompt.clone(),
        some => format!("{}\n\nIt is shown: {}", a.prompt.trim(), some.join(", ")),
    };
    let allowed = approve::approve(
        state,
        Card {
            action: Action::Picture,
            me,
            target: None,
            to: Some(Assistant::ChatGpt),
            computer: place.name(state),
            machine: place.machine().map(str::to_string),
            folder: Some(Path::new(&cwd).join(&folder).to_string_lossy().into_owned()),
            project_name: me.project_name.clone(),
            message: Some(&told),
            last: None,
            tools: false,
            dangerous: None,
            caller_unprompted: false,
        },
    )
    .await?;
    let ask = draw::Ask {
        prompt: a.prompt.clone(),
        references: shown,
    };
    let picture = match place.machine() {
        Some(there) => elsewhere::draw_there(state, there, &ask).await?,
        None => draw::draw(state, ask)
            .await
            .map_err(|e| ToolError::new(e.code, e.message))?,
    };
    let name = [
        a.name.as_deref(),
        picture.prompt.as_deref(),
        Some(&a.prompt),
    ]
    .into_iter()
    .flatten()
    .map(images::slug)
    .find(|n| !n.is_empty())
    .unwrap_or_else(|| "picture".into());
    let reserved = crate::orchestration::projects::reserved(state);
    let (bytes, media_type) = (picture.bytes, picture.media_type);
    let saved = tokio::task::spawn_blocking(move || {
        images::write_into(
            Path::new(&cwd),
            &folder,
            &name,
            &bytes,
            media_type,
            &reserved,
        )
    })
    .await
    .map_err(|e| ToolError::new("internal", e.to_string()))?
    .map_err(|e| ToolError::new(e.code, e.message))?;
    approve::audit(
        state,
        "image.create",
        me,
        None,
        place.machine(),
        Some(&a.prompt),
        json!({ "file": saved.file, "references": names.len(), "rule": allowed.rule }),
    );
    Ok(approve::strip_nulls(json!({
        "file": saved.file,
        "path": saved.path,
        "madeFrom": picture.prompt,
        "madeOn": place.machine().map(|_| place.name(state)),
        "approvedBy": allowed.by,
        "note": "Look at it with Read before you use it.",
    })))
}
