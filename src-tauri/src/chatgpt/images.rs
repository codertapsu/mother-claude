//! The pictures of a ChatGPT conversation: the ones it made and the ones it
//! was shown, served from Codex, and saved into the project when a person
//! says so (docs/CHATGPT.md).
//!
//! A picture is named by its item and its place in it, never by a path: the
//! item is asked of Codex, and a file it names is read only inside the
//! folder Codex saves its pictures in.

use std::path::{Path, PathBuf};

use axum::extract::{Path as UrlPath, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::events::{self, Picture};
use super::routes::rpc_error;
use crate::claude::ids;
use crate::claude::uievents::sniff_image;
use crate::server::auth::Authed;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::{data::locked_down, Body};
use crate::state::AppState;

/// The largest picture served.
const BYTES_MAX: usize = 40 * 1024 * 1024;
/// Where one is saved in a project unless asked otherwise.
const SAVE_FOLDER: &str = "pictures";

/// One picture, read.
#[derive(Debug)]
pub struct Bytes {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
    /// What it was asked for with, when it was made.
    pub prompt: Option<String>,
}

fn no_picture() -> ApiError {
    ApiError::not_found("no_picture", "This picture is not available any more.")
}

/// Codex's folder of generated pictures.
pub(super) fn made_in(state: &AppState) -> Option<PathBuf> {
    Some(state.chatgpt.rpc.home()?.join("generated_images"))
}

/// Read picture `n` of an item.
pub async fn read(
    state: &AppState,
    id: &str,
    turn: &str,
    item: &str,
    n: usize,
) -> ApiResult<Bytes> {
    ids::require_session_id(id)?;
    if !ids::is_simple_id(turn) || !ids::is_simple_id(item) || n > 64 {
        return Err(no_picture());
    }
    if !state.chatgpt.threads.has(id) {
        return Err(ApiError::no_such_session(id));
    }
    let answer = state
        .chatgpt
        .rpc
        .call(
            state,
            "thread/items/read",
            json!({ "threadId": id, "turnId": turn, "itemIds": [item] }),
        )
        .await
        .map_err(rpc_error)?;
    let found = answer
        .get("data")
        .and_then(Value::as_array)
        .and_then(|d| d.first())
        .and_then(|e| e.get("item"))
        .cloned()
        .ok_or_else(no_picture)?;
    let root = made_in(state);
    tokio::task::spawn_blocking(move || picture_from(&found, n, root.as_deref()))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(no_picture)
}

/// Picture `n` of an item as Codex sent it.
pub(super) fn picture_from(item: &Value, n: usize, root: Option<&Path>) -> Option<Bytes> {
    let bytes = bytes_of(item, n, root)?;
    let media_type = sniff_image(&bytes)?;
    Some(Bytes {
        bytes,
        media_type,
        prompt: item
            .get("revisedPrompt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// The bytes of picture `n`: its file inside `root`, else what the item
/// carries.
fn bytes_of(item: &Value, n: usize, root: Option<&Path>) -> Option<Vec<u8>> {
    let from_file = |path: &str| {
        let real = ids::under_root(root?, Path::new(path))?;
        let size = std::fs::metadata(&real).ok()?.len();
        (size <= BYTES_MAX as u64)
            .then(|| std::fs::read(&real).ok())
            .flatten()
    };
    let from_text = |data: &str| {
        (data.len() <= BYTES_MAX / 3 * 4 + 8)
            .then(|| {
                base64::engine::general_purpose::STANDARD
                    .decode(data.trim())
                    .ok()
            })
            .flatten()
    };
    match events::picture_at(item, n)? {
        Picture::Data(d) => from_text(&d),
        Picture::File(p) => from_file(&p).or_else(|| {
            // Its file is gone: the conversation still has it.
            item.get("result")
                .and_then(Value::as_str)
                .and_then(from_text)
        }),
    }
}

/// `GET /api/sessions/{id}/pictures/{turn}/{item}/{n}`.
pub async fn get(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    UrlPath((id, turn, item, n)): UrlPath<(String, String, String, usize)>,
) -> ApiResult<Response> {
    let picture = read(&state, &id, &turn, &item, n).await?;
    Ok(locked_down(
        picture.bytes.into_response(),
        picture.media_type,
    ))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SaveBody {
    /// Inside the project (default `pictures`).
    pub folder: Option<String>,
    /// Without its ending (default: from what it was asked for with).
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub path: String,
    /// Relative to the project.
    pub file: String,
}

/// `POST /api/sessions/{id}/pictures/{turn}/{item}/{n}/save`: put it into
/// the conversation's folder, never over a file.
pub async fn save(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    UrlPath((id, turn, item, n)): UrlPath<(String, String, String, usize)>,
    Body(body): Body<SaveBody>,
) -> ApiResult<Json<Saved>> {
    let picture = read(&state, &id, &turn, &item, n).await?;
    let cwd = state
        .chatgpt
        .threads
        .cwd_of(&id)
        .ok_or_else(|| ApiError::no_such_session(&id))?;
    let folder = body.folder.unwrap_or_else(|| SAVE_FOLDER.into());
    let name = body
        .name
        .as_deref()
        .map(named)
        .filter(|n| !n.is_empty())
        .or_else(|| {
            picture
                .prompt
                .as_deref()
                .map(slug)
                .filter(|n| !n.is_empty())
        })
        .unwrap_or_else(|| "picture".into());
    let reserved = crate::orchestration::projects::reserved_inside(&state, Path::new(&cwd));
    let saved = tokio::task::spawn_blocking(move || {
        write_into(
            Path::new(&cwd),
            &folder,
            &name,
            &picture.bytes,
            picture.media_type,
            Naming::New,
            &reserved,
        )
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))??;
    Ok(Json(saved))
}

/// A file name from words: `A flat blue circle, no text` →
/// `a-flat-blue-circle-no-text`.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.chars().count() >= 48 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

/// A file name somebody gave, without a picture's ending: as it is when it
/// is one, else from its words ([`slug`]).
pub fn named(name: &str) -> String {
    let name = name.trim();
    let ending = |end: &str| {
        let pictures = ["png", "jpg", "jpeg", "gif", "webp"];
        pictures.contains(&end.to_ascii_lowercase().as_str())
    };
    let stem = match name.rsplit_once('.') {
        Some((stem, end)) if ending(end) => stem,
        _ => name,
    };
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    match stem.chars().all(plain) && !stem.starts_with(['.', '-']) && stem.len() <= 120 {
        true => stem.trim_end_matches('.').to_string(),
        false => slug(stem),
    }
}

fn invalid_folder(why: &str) -> ApiError {
    ApiError::unprocessable("invalid_folder", why.to_string())
}

/// `folder` names one inside the project (not whether a link leads out of
/// it: [`write_into`]).
pub fn inside(folder: &str) -> ApiResult<()> {
    let ok = Path::new(folder).components().all(|c| {
        matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    });
    ok.then_some(())
        .ok_or_else(|| invalid_folder("Name a folder inside the project."))
}

/// The ending of a picture's file.
pub fn ending(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    }
}

/// Which file a picture becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// A new one: of that name, or with a number after it when files have it.
    New,
    /// A new one of that name and no other ([`free_name`] gave it).
    Exactly,
    /// The one of that name, whether it is there or not.
    Over,
}

/// `name`, with a number after it when files have it in `<project>/<folder>`:
/// the file a new picture becomes, for one who must know it before.
pub fn free_name(project: &Path, folder: &str, name: &str, media_type: &str) -> String {
    let dir = project.join(folder);
    let taken = |n: &String| {
        let file = dir.join(format!("{n}.{}", ending(media_type)));
        std::fs::symlink_metadata(file).is_ok()
    };
    let mut names = (1..1000).map(|n| numbered(name, n));
    names.find(|n| !taken(n)).unwrap_or_else(|| name.into())
}

fn numbered(name: &str, n: usize) -> String {
    match n {
        1 => name.to_string(),
        n => format!("{name}-{n}"),
    }
}

/// Write a picture into `<project>/<folder>` as `naming` says. Nothing is
/// made before it is known where that leads.
pub fn write_into(
    project: &Path,
    folder: &str,
    name: &str,
    bytes: &[u8],
    media_type: &str,
    naming: Naming,
    reserved: &[PathBuf],
) -> ApiResult<Saved> {
    use std::io::Write;
    inside(folder)?;
    let relative = Path::new(folder);
    let failed = |e: std::io::Error| ApiError::internal(format!("Could not save the picture: {e}"));
    let dir = project.join(relative);
    let root = crate::claude::paths::canonicalize(project).map_err(failed)?;
    // A link out of the project is not inside it.
    let place = || -> ApiResult<PathBuf> {
        let real = crate::claude::paths::leads_to(&dir).filter(|r| r.starts_with(&root));
        let real = real.ok_or_else(|| invalid_folder("That folder leads out of the project."))?;
        crate::user_file::check_place(&real.join(name), reserved)
            .map_err(|e| ApiError::unprocessable("invalid_folder", e))?;
        Ok(real)
    };
    place()?;
    std::fs::create_dir_all(&dir).map_err(failed)?;
    let real = place()?;
    let ending = ending(media_type);
    let saved = |path: &Path, file: &str| Saved {
        path: path.to_string_lossy().into_owned(),
        file: relative.join(file).to_string_lossy().replace('\\', "/"),
    };
    if naming == Naming::Over {
        let file = format!("{name}.{ending}");
        let path = real.join(&file);
        // Never what a link of that name leads to, nor a folder.
        if std::fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err(ApiError::conflict(
                "name_taken",
                format!("{file} is there and is not a file of its own."),
            ));
        }
        let new = real.join(format!(".mc-{}.tmp", uuid::Uuid::new_v4().simple()));
        let written = std::fs::write(&new, bytes).and_then(|_| std::fs::rename(&new, &path));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&new);
            return Err(failed(e));
        }
        return Ok(saved(&path, &file));
    }
    let names = if naming == Naming::New { 1000 } else { 2 };
    for n in 1..names {
        let file = format!("{}.{ending}", numbered(name, n));
        let path = real.join(&file);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                f.write_all(bytes).map_err(failed)?;
                return Ok(saved(&path, &file));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(failed(e)),
        }
    }
    let why = match naming {
        Naming::New => "Too many pictures have this name.",
        _ => "A file has this name by now.",
    };
    Err(ApiError::conflict("name_taken", why))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n rest";

    #[test]
    fn a_file_is_read_only_where_codex_saves_its_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("generated_images");
        std::fs::create_dir_all(root.join("t")).unwrap();
        let good = root.join("t/a.png");
        std::fs::write(&good, PNG).unwrap();
        let secret = dir.path().join("auth.json");
        std::fs::write(&secret, "secret").unwrap();
        let item = |path: &Path| json!({ "type": "imageGeneration", "id": "x", "savedPath": path.to_str().unwrap() });
        assert_eq!(bytes_of(&item(&good), 0, Some(&root)).unwrap(), PNG);
        assert_eq!(bytes_of(&item(&secret), 0, Some(&root)), None);
        assert_eq!(
            bytes_of(&item(&root.join("../auth.json")), 0, Some(&root)),
            None
        );
        assert_eq!(bytes_of(&item(&good), 0, None), None);
        // A file that is gone: what the conversation carries.
        let mut gone = item(&root.join("t/gone.png"));
        gone["result"] = json!(base64::engine::general_purpose::STANDARD.encode(PNG));
        assert_eq!(bytes_of(&gone, 0, Some(&root)).unwrap(), PNG);
    }

    #[test]
    fn a_picture_is_saved_beside_the_others_never_over_one() {
        let dir = tempfile::tempdir().unwrap();
        let write = |folder: &str, bytes: &[u8], naming: Naming| {
            let name = "blue-circle";
            write_into(dir.path(), folder, name, bytes, "image/png", naming, &[])
        };
        let save = |folder: &str| write(folder, PNG, Naming::New);
        assert_eq!(save("pictures").unwrap().file, "pictures/blue-circle.png");
        assert_eq!(save("pictures").unwrap().file, "pictures/blue-circle-2.png");
        assert_eq!(
            save("social/post").unwrap().file,
            "social/post/blue-circle.png"
        );
        assert_eq!(
            std::fs::read(dir.path().join("pictures/blue-circle-2.png")).unwrap(),
            PNG
        );
        // The name it will get is known before, and is then the one it gets.
        let free = free_name(dir.path(), "pictures", "blue-circle", "image/png");
        assert_eq!(free, "blue-circle-3");
        assert_eq!(free_name(dir.path(), "none", "x", "image/png"), "x");
        let taken = write("pictures", PNG, Naming::Exactly).unwrap_err();
        assert_eq!(taken.code, "name_taken");
        assert!(!dir.path().join("pictures/blue-circle-3.png").exists());
        for out in ["../x", "/etc", "a/../../x"] {
            assert!(save(out).is_err(), "{out}");
        }
        // Over it only when that is asked for, and only over a file.
        let newer = [PNG, b" newer"].concat();
        let saved = write("pictures", &newer, Naming::Over).unwrap();
        assert_eq!(saved.file, "pictures/blue-circle.png");
        assert_eq!(std::fs::read(&saved.path).unwrap(), newer);
        assert!(
            write("new", PNG, Naming::Over).is_ok(),
            "or where there is none"
        );
        std::fs::create_dir_all(dir.path().join("art/blue-circle.png")).unwrap();
        assert!(write("art", PNG, Naming::Over).is_err());
        let left = std::fs::read_dir(dir.path().join("pictures")).unwrap();
        assert_eq!(left.count(), 2, "nothing half written");
        let kept = write_into(
            dir.path(),
            "pictures",
            "x",
            PNG,
            "image/png",
            Naming::New,
            &[crate::claude::paths::canonicalize(dir.path()).unwrap()],
        );
        assert!(kept.is_err(), "nor into a folder that is not for files");
        // Refused before anything is made there.
        let config = dir.path().join("config");
        std::fs::create_dir(&config).unwrap();
        let reserved = [crate::claude::paths::canonicalize(&config).unwrap()];
        let into = |folder: &str| {
            write_into(
                dir.path(),
                folder,
                "x",
                PNG,
                "image/png",
                Naming::New,
                &reserved,
            )
        };
        assert!(into("config/skills/art").is_err());
        assert_eq!(std::fs::read_dir(&config).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_leads_out_of_the_project_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("p");
        let out = dir.path().join("out");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::os::unix::fs::symlink(&out, project.join("link")).unwrap();
        for folder in ["link", "link/new/deeper"] {
            assert!(write_into(&project, folder, "x", PNG, "image/png", Naming::New, &[]).is_err());
        }
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0, "nothing made");
        // One that leads elsewhere inside it is.
        std::fs::create_dir(project.join("art")).unwrap();
        std::os::unix::fs::symlink("art", project.join("inside")).unwrap();
        let saved = write_into(
            &project,
            "inside/new",
            "x",
            PNG,
            "image/png",
            Naming::New,
            &[],
        )
        .unwrap();
        assert!(Path::new(&saved.path).is_file());
        assert!(project.join("art/new/x.png").is_file());
        // What a link of its name leads to is not written over.
        std::fs::write(out.join("theirs.png"), "theirs").unwrap();
        std::os::unix::fs::symlink(out.join("theirs.png"), project.join("art/y.png")).unwrap();
        assert!(write_into(&project, "art", "y", PNG, "image/png", Naming::Over, &[]).is_err());
        assert_eq!(std::fs::read(out.join("theirs.png")).unwrap(), b"theirs");
    }

    #[test]
    fn names_come_from_words() {
        assert_eq!(
            slug("A flat blue circle, no text!"),
            "a-flat-blue-circle-no-text"
        );
        assert_eq!(slug("Ảnh ngày hội ✓"), "ảnh-ngày-hội");
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
        assert_eq!(slug("—"), "");
        assert!(slug(&"long word ".repeat(30)).chars().count() <= 48);
        // One that is a file's name already stays it.
        for (given, name) in [
            ("launch_v2", "launch_v2"),
            ("Launch.PNG", "Launch"),
            ("post-1.2.jpeg", "post-1.2"),
            ("Launch day.png", "launch-day"),
            ("art/launch.png", "art-launch"),
            ("../x", "x"),
            (".hidden", "hidden"),
            ("--", ""),
        ] {
            assert_eq!(named(given), name, "{given}");
        }
    }
}
