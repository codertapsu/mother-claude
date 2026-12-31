//! Pictures: from ChatGPT for a Claude session (`image_create`), a ChatGPT
//! conversation's own as a file (`image_save`), and a file it looks at
//! (`image_show`).
//!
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
//!
//! `image_save` puts a picture the conversation made into its folder: a
//! change of a file like any other it makes. A role of a team is answered by
//! its guard; else a conversation that may change its folder does so, and
//! one that may only read there asks ([`may_save`]).
//!
//! `image_show` hands it a picture file of its folder in a size it can take
//! (`chatgpt::show`): what it may open itself, so nobody is asked.
//!
//! The first two give a picture the exact `size` it is needed in, when asked to
//! (`chatgpt::fit`): ChatGPT chooses one near what it hears.

use std::path::Path;

use base64::Engine as _;
use serde_json::{json, Value};

use super::approve::{self, Action, Card};
use super::target::{self, Me};
use crate::chatgpt::fit::{self, Size};
use crate::chatgpt::{approvals, draw, elsewhere, images, show, transcript};
use crate::claude::model::{
    Access, Assistant, ImageInput, PendingItem, PendingKind, PendingSource,
};
use crate::extension::upload;
use crate::mcp::{Content, ToolError, ToolOutput};
use crate::orchestration::guard::{self, Answer, Asks};
use crate::server::error::ApiError;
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
    /// Exactly how large the file is to be.
    pub size: Option<Size>,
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

/// Whether the session's role may write the file `name` there (a role of a
/// team only).
async fn may_write(
    state: &AppState,
    session: &str,
    cwd: &str,
    folder: &str,
    name: &str,
) -> Result<(), ToolError> {
    let file = Path::new(cwd).join(folder).join(name);
    let input = json!({ "file_path": file.to_string_lossy() });
    match guard::decide(state, session, "Write", &input, Some(cwd)).await {
        Some(why) => Err(ToolError::new("not_yours", why)),
        None => Ok(()),
    }
}

fn as_told(e: ApiError) -> ToolError {
    ToolError::new(e.code, e.message)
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
    let usual = || guard::place_for(state, &me.session, &cwd, FOLDER);
    let folder = a.folder.unwrap_or_else(usual);
    images::inside(&folder).map_err(as_told)?;
    // Before anything is asked or drawn: under the name it most likely gets.
    let likely = name_for(a.name.as_deref(), &[]) + ".png";
    may_write(state, &me.session, &cwd, &folder, &likely).await?;
    let (st, dir, paths) = (state.clone(), cwd.clone(), a.references);
    let (names, shown) = tokio::task::spawn_blocking(move || references(&st, &dir, &paths))
        .await
        .map_err(|e| ToolError::new("internal", e.to_string()))??;
    // (Drawn in the proportions of its size, little of it is cut off.)
    let prompt = match a.size {
        Some(size) => format!("{}\n\n{}", a.prompt.trim(), size.proportions()),
        None => a.prompt.clone(),
    };
    // The card names what leaves with the words.
    let told = match names.as_slice() {
        [] => prompt.clone(),
        some => format!("{}\n\nIt is shown: {}", prompt.trim(), some.join(", ")),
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
            later: false,
        },
    )
    .await?;
    let ask = draw::Ask {
        prompt,
        references: shown,
    };
    let picture = match place.machine() {
        Some(there) => elsewhere::draw_there(state, there, &ask).await?,
        None => draw::draw(state, ask).await.map_err(as_told)?,
    };
    // (One that cannot be made that size is still a picture they paid for.)
    let (picture, fitted) = match sized(picture, a.size).await {
        Ok(done) => done,
        Err((picture, why)) => (picture, Some(format!("{why} It is as ChatGPT made it."))),
    };
    let words = [picture.prompt.as_deref(), Some(&a.prompt)];
    let name = name_for(a.name.as_deref(), &words);
    let prompt = picture.prompt.clone();
    let saved = write_new(state, me, cwd, folder, name, picture).await?;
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
        "madeFrom": prompt,
        "madeOn": place.machine().map(|_| place.name(state)),
        "size": fitted,
        "approvedBy": allowed.by,
        "note": "Look at it with Read before you use it.",
    })))
}

/// `picture` in exactly the `size` that was asked for, and what was done to it;
/// or itself, and why it cannot be.
async fn sized(
    mut picture: images::Bytes,
    size: Option<Size>,
) -> Result<(images::Bytes, Option<String>), (images::Bytes, String)> {
    let Some(size) = size else {
        return Ok((picture, None));
    };
    let bytes = picture.bytes.clone();
    let done = tokio::task::spawn_blocking(move || fit::fit(&bytes, size)).await;
    match done.map_err(|e| e.to_string()).and_then(|f| f) {
        Ok(f) => {
            let told = f.told();
            picture.bytes = f.bytes;
            Ok((picture, Some(told)))
        }
        Err(why) => Err((picture, why)),
    }
}

/// A picture's file name: the one given, else the first there is from what
/// it was made with.
fn name_for(given: Option<&str>, words: &[Option<&str>]) -> String {
    let given = given.map(images::named);
    let words = words.iter().flatten().map(|w| images::slug(w));
    let mut names = given.into_iter().chain(words);
    names
        .find(|n| !n.is_empty())
        .unwrap_or_else(|| "picture".into())
}

/// Write a picture as a new file, one the session's role may make under the
/// very name it gets.
async fn write_new(
    state: &AppState,
    me: &Me,
    cwd: String,
    folder: String,
    name: String,
    picture: images::Bytes,
) -> Result<images::Saved, ToolError> {
    let mut left = 5;
    loop {
        let free = images::free_name(Path::new(&cwd), &folder, &name, picture.media_type);
        let file = format!("{free}.{}", images::ending(picture.media_type));
        may_write(state, &me.session, &cwd, &folder, &file).await?;
        let naming = images::Naming::Exactly;
        match write(state, &cwd, &folder, &free, &picture, naming).await {
            // Somebody made that one meanwhile.
            Err(e) if e.code == "name_taken" && left > 0 => left -= 1,
            done => return done,
        }
    }
}

async fn write(
    state: &AppState,
    cwd: &str,
    folder: &str,
    name: &str,
    picture: &images::Bytes,
    naming: images::Naming,
) -> Result<images::Saved, ToolError> {
    let project = std::path::PathBuf::from(cwd);
    let reserved = crate::orchestration::projects::reserved_inside(state, &project);
    let (folder, name) = (folder.to_string(), name.to_string());
    let (bytes, media_type) = (picture.bytes.clone(), picture.media_type);
    let written = tokio::task::spawn_blocking(move || {
        images::write_into(
            &project, &folder, &name, &bytes, media_type, naming, &reserved,
        )
    });
    let written = written.await;
    written
        .map_err(|e| ToolError::new("internal", e.to_string()))?
        .map_err(as_told)
}

/// What `image_save` is asked with.
pub(super) struct Save {
    pub name: Option<String>,
    pub folder: Option<String>,
    /// Which of its pictures: 1 is the newest.
    pub nth: usize,
    /// Over the file of that name.
    pub replace: bool,
    /// Exactly how large the file is to be.
    pub size: Option<Size>,
}

/// `image_save`.
pub(super) async fn save(state: &AppState, me: &Me, a: Save) -> Result<Value, ToolError> {
    let id = &me.session;
    let kept = state.chatgpt.threads.get(id);
    let kept = kept.ok_or_else(target::unknown_caller)?;
    let made = transcript::made(state, id).await.map_err(as_told)?;
    let Some(one) = made.get(a.nth.saturating_sub(1)) else {
        let why = match made.len() {
            0 => "You made no picture in this conversation: make it first, then save it.".into(),
            n => format!("You made {n} here so far: 1 is the newest."),
        };
        return Err(ToolError::new("no_picture", why));
    };
    let usual = || guard::place_for(state, id, &kept.cwd, FOLDER);
    let folder = a.folder.unwrap_or_else(usual);
    images::inside(&folder).map_err(as_told)?;
    let picture = images::read(state, id, &one.turn, &one.item, 0);
    let picture = picture.await.map_err(as_told)?;
    let made = sized(picture, a.size).await;
    let (picture, fitted) = made.map_err(|(_, why)| {
        let why = format!("{why} Leave size out to save it as it is.");
        ToolError::new("no_size", why)
    })?;
    let named = name_for(a.name.as_deref(), &[one.prompt.as_deref()]);
    let (naming, name) = match a.replace {
        true => (images::Naming::Over, named),
        // The very file it makes is the one that is asked for.
        false => {
            let free = images::free_name(Path::new(&kept.cwd), &folder, &named, picture.media_type);
            (images::Naming::Exactly, free)
        }
    };
    let file = format!("{name}.{}", images::ending(picture.media_type));
    let path = Path::new(&kept.cwd).join(&folder).join(file);
    let path = path.to_string_lossy();
    let what = one.prompt.as_deref().unwrap_or("A picture");
    may_save(state, id, kept.access, &kept.cwd, &path, what, a.replace).await?;
    let saved = write(state, &kept.cwd, &folder, &name, &picture, naming).await?;
    Ok(approve::strip_nulls(json!({
        "file": saved.file,
        "path": saved.path,
        "size": fitted,
    })))
}

/// Why `image_show` shows nothing of `file`.
fn not_shown(file: &str) -> ToolError {
    ToolError::new(
        "no_picture",
        format!(
            "{file} is none you can be shown: only a file in this conversation's folder, and none \
             that usually holds secrets."
        ),
    )
}

/// `image_show`: the picture `file` of the conversation's folder, or `part` of
/// it.
pub(super) async fn show(
    state: &AppState,
    me: &Me,
    file: String,
    part: Option<show::Part>,
) -> Result<ToolOutput, ToolError> {
    let cwd = me.folder.as_deref().ok_or_else(|| {
        ToolError::new(
            "no_folder",
            "Mother Claude does not know this conversation's folder, so it cannot find a file \
             there.",
        )
    })?;
    let checked = upload::check(state, Some(cwd), std::slice::from_ref(&file));
    let files = checked.map_err(|e| match e.code.as_str() {
        "upload_refused" => not_shown(&file),
        _ => e,
    })?;
    let Some(found) = files.into_iter().next() else {
        return Err(ToolError::invalid("Name the picture (file)."));
    };
    // (Nor one in a folder its user approved for uploads.)
    let own = upload::canonical(Path::new(cwd));
    if !own.is_some_and(|own| found.path.starts_with(own)) {
        return Err(not_shown(&file));
    }
    let name = found.name.clone();
    let no = |why: String| ToolError::new("no_picture", format!("{name} cannot be shown: {why}."));
    if found.size > show::FILE_MAX {
        let most = upload::size_label(show::FILE_MAX);
        return Err(no(format!("it is larger than {most}")));
    }
    let path = found.path.clone();
    let read = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| format!("it cannot be read: {e}"))?;
        show::shown(&bytes, part)
    });
    let shown = read.await.map_err(|e| no(e.to_string()))?.map_err(no)?;
    let (is, was) = (shown.is, shown.was);
    let size = upload::size_label(found.size);
    let whole = format!("{name} is {} x {} pixels, {size}.", was.width, was.height);
    let said = match shown.part {
        Some(p) => format!(
            "{whole} This is the part of {} x {} from {}, {} on, shown at {} x {}.",
            p.width, p.height, p.x, p.y, is.width, is.height
        ),
        None if is == was => format!("{whole} This is all of it."),
        None => format!(
            "{whole} This is all of it, shown at {} x {}. To see a part more closely, name it in \
             the picture's own pixels (part).",
            is.width, is.height
        ),
    };
    Ok(ToolOutput {
        content: vec![
            Content::Text { text: said },
            Content::Image {
                data: base64::engine::general_purpose::STANDARD.encode(&shown.jpeg),
                mime_type: "image/jpeg".into(),
            },
        ],
        structured_content: None,
        is_error: false,
    })
}

/// Whether conversation `id` may make the file `path`, as it may change any
/// other there: a team's guard says so for a role, what it may do by itself
/// (`access`) for another; else a person does, on a card.
async fn may_save(
    state: &AppState,
    id: &str,
    access: Access,
    cwd: &str,
    path: &str,
    what: &str,
    replace: bool,
) -> Result<(), ToolError> {
    let files = [path.to_string()];
    let danger = approvals::danger_of(&files, Some(cwd));
    let dangerous = danger.is_some();
    let asks = Asks::Changes {
        files: &files,
        dangerous,
    };
    match guard::chatgpt_asks(state, id, asks, Some(cwd)) {
        Answer::Allow => return Ok(()),
        Answer::Deny(why) => return Err(ToolError::new("not_yours", why)),
        Answer::Ask => {}
    }
    if access == Access::Full || (access == Access::Folder && !dangerous) {
        return Ok(());
    }
    let does = if replace { "replace" } else { "save" };
    let card = PendingItem {
        session_id: id.to_string(),
        kind: PendingKind::Permission,
        source: PendingSource::ChatGpt,
        tool_name: Some("Write".into()),
        title: format!("ChatGPT wants to {does} a picture"),
        detail: Some(path.to_string()),
        input: Some(json!({ "file_path": path, "files": files, "description": what })),
        dangerous,
        dangerous_reason: danger,
        ..PendingItem::default()
    };
    approve::ask(state, card, "saving that picture").await?;
    Ok(())
}
