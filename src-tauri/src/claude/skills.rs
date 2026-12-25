//! Skills, from Mother Claude (docs/SKILLS.md): added to one session, to a
//! project or everywhere, and moved between the three.
//!
//! A skill is a folder with a `SKILL.md`. Claude Code reads a project's
//! (`<project>/.claude/skills/<name>/`) and a person's
//! (`<config dir>/skills/<name>/`) by itself; one session's own are Mother
//! Claude's, a plugin folder in its data dir that only that session is
//! given ([`live`]).
//!
//! * **Shown first.** What is added was read before ([`source`]) and is held
//!   here until it is added, so what the person saw is what is written.
//! * **Written like everything in a config directory**: on an explicit
//!   action, never a shared file (`.claude.json`, `history.jsonl`), what a
//!   change takes away kept for its undo ([`changes`]), `SKILL.md` last. It
//!   touches the skill's own folder only, so it runs beside live sessions.
//! * **Never ours to change**: what claude.ai synced (`synced/`), a skill
//!   that is a link (only the link goes), a plugin's.
//!
//! Every change needs the dangerous right (`server::routes::skills`): a skill
//! tells Claude what to do and may bring programs and commands of its own.

pub mod changes;
pub mod files;
pub mod live;
pub mod source;
pub mod text;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::claude::accounts::DEFAULT_ID;
use crate::claude::{ids, paths};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

use changes::{Change, NoUndo, What, Work};
use files::{File, SKILL_MD};

/// claude.ai's skills in a config directory's `skills/`: Claude Code keeps
/// them in step, and would undo any change here.
const SYNCED: &str = "synced";
/// The longest name a skill gets here.
const NAME_MAX: usize = 64;
/// A `SKILL.md` written in the app, at most.
pub const TEXT_MAX: usize = 256 * 1024;
/// How many changes are offered to undo.
const CHANGES_SHOWN: usize = 100;

/// Where a skill applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "level", rename_all = "camelCase")]
pub enum Place {
    /// One session Mother Claude runs, or continues.
    Session { session: String },
    /// Every session in a project's folder.
    Project { project: String },
    /// Every session on this computer, of an account (none: the Default).
    Everywhere {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
}

impl Place {
    /// `session` | `project` | `everywhere`: all an audit line says of it.
    pub fn level(&self) -> &'static str {
        match self {
            Self::Session { .. } => "session",
            Self::Project { .. } => "project",
            Self::Everywhere { .. } => "everywhere",
        }
    }

    /// What stands before a skill's name in its command there.
    fn prefix(&self) -> &'static str {
        match self {
            Self::Session { .. } => live::PREFIX,
            _ => "",
        }
    }
}

/// What Mother Claude keeps about skills while it runs (AppState:
/// `state.skills`).
#[derive(Debug, Default)]
pub struct Skills {
    /// What was read and may be added.
    pub read: source::Shelf,
    /// The sessions whose own skills still have to be loaded.
    pub(crate) waits: live::Waits,
    /// One change at a time.
    changing: tokio::sync::Mutex<()>,
}

/// What the person should know before they add a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum About {
    /// Commands that run as it is used, before Claude reads it.
    Runs,
    /// Hooks: commands Claude Code runs by itself.
    Hooks,
    /// Tools Claude may use without asking meanwhile.
    Tools,
    /// Programs that come with it.
    Programs,
    /// Files whose names usually hold a secret.
    Secrets,
    /// Characters nobody sees.
    Hidden,
    /// It asks for a model or an effort of its own.
    Model,
    /// It works in an agent of its own.
    Agent,
    /// It does not say what it is for: Claude cannot tell when to use it.
    NoDescription,
    /// Settings that could not be read here: Claude Code may read them.
    Unread,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub about: About,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileView {
    pub path: String,
    pub bytes: u64,
    /// It can be shown as a text.
    pub text: bool,
}

/// A skill in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Its folder's name: how it is addressed here.
    pub name: String,
    /// What a person types to use it (`/pdf`, `/session:pdf`).
    pub command: String,
    pub description: String,
    pub files: usize,
    pub bytes: u64,
    /// When something in it last changed (epoch ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<i64>,
    /// Claude may use it by itself.
    pub by_itself: bool,
    /// A person can call it with `/`.
    pub by_hand: bool,
    /// Its folder is a link: only the link can go from here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<String>,
    /// A session's own: the running session has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaded: Option<bool>,
}

/// A skill with everything in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub name: String,
    pub command: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    pub by_itself: bool,
    pub by_hand: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    /// Its `SKILL.md`, whole.
    pub text: String,
    pub files: Vec<FileView>,
    pub bytes: u64,
    pub notes: Vec<Note>,
    /// Why it cannot be added, or not be moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The digest of its files: what a change names, so that it is this
    /// skill it changes.
    pub rev: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<String>,
}

// ─────────────────────────────── names ───────────────────────────────

/// A name for a new skill: lower-case letters, digits and hyphens, as Claude
/// Code asks for, and none it keeps for itself.
pub fn check_new_name(name: &str) -> ApiResult<()> {
    let bad = |why: &str| Err(ApiError::unprocessable("invalid_name", why.to_string()));
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if name.is_empty() || name.len() > NAME_MAX || !name.chars().all(plain) {
        return bad("A skill's name has lower-case letters, digits and hyphens, at most 64.");
    }
    // (Two in a row are part of what ends the front matter.)
    if name.starts_with('-') || name.ends_with('-') || name.contains("--") {
        return bad("A skill's name has single hyphens, within it.");
    }
    if name == SYNCED || name.starts_with("anthropic-skills") || paths::portable_name(name) != name
    {
        return bad("That name is kept for something else. Choose another one.");
    }
    Ok(())
}

/// A name like `raw` that [`check_new_name`] takes, if anything is left of it.
pub fn name_from(raw: &str) -> Option<String> {
    let mut out = String::new();
    for c in raw.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(NAME_MAX);
    let out = out.trim_end_matches('-').to_string();
    check_new_name(&out).is_ok().then_some(out)
}

/// The folder of a skill that is there, by its folder's name.
fn existing(folder: &Path, name: &str) -> ApiResult<PathBuf> {
    let missing = || {
        ApiError::not_found(
            "skill_not_found",
            "This skill is not there any more. Reload the page.",
        )
    };
    let one = files::check_path(name).is_ok() && !name.contains('/') && !name.starts_with('.');
    if !one || name == SYNCED {
        return Err(missing());
    }
    let dir = folder.join(name);
    if !dir.join(SKILL_MD).is_file() {
        return Err(missing());
    }
    Ok(dir)
}

/// Where a skill's folder leads, when it is a link.
fn link_of(dir: &Path) -> Option<String> {
    let kind = std::fs::symlink_metadata(dir).ok()?.file_type();
    if !kind.is_symlink() {
        return None;
    }
    let to = paths::leads_to(dir).or_else(|| std::fs::read_link(dir).ok())?;
    Some(to.to_string_lossy().into_owned())
}

// ─────────────────────────────── places ───────────────────────────────

/// The folder a project's sessions read their skills from: its repository's
/// top — in a git worktree the worktree's when it has skills of its own,
/// else the main checkout's, as Claude Code reads them. A folder in no
/// repository, or in one that is the person's home, is its own.
pub fn project_of(state: &AppState, cwd: &Path) -> PathBuf {
    let Some(top) = repository_top(cwd) else {
        return cwd.to_path_buf();
    };
    match is_config_parent(state, &top) {
        true => cwd.to_path_buf(),
        false => top,
    }
}

fn repository_top(cwd: &Path) -> Option<PathBuf> {
    let repo = git2::Repository::discover(cwd).ok()?;
    let top = repo.workdir()?.to_path_buf();
    if repo.is_worktree() && !skills_in(&top).is_dir() {
        let main = repo.commondir().parent().map(Path::to_path_buf);
        let named = repo.commondir().file_name().is_some_and(|n| n == ".git");
        if let Some(main) = main.filter(|m| named && m.is_dir()) {
            return Some(paths::canonical_or_given(&main));
        }
    }
    Some(paths::canonical_or_given(&top))
}

fn skills_in(project: &Path) -> PathBuf {
    project.join(".claude").join("skills")
}

/// `dir/.claude` is an account's config directory: `dir` is the home folder.
fn is_config_parent(state: &AppState, dir: &Path) -> bool {
    let own = dir.join(".claude");
    let homes = state.accounts.homes();
    let mut bases = homes.iter().map(|(_, h)| h.base());
    bases.any(|b| paths::same_dir(b, &own))
}

/// The skills folder of a project: an existing folder of this computer,
/// never a config directory or Mother Claude's own data, and nowhere a link
/// in the project leads out of it.
fn project_folder(state: &AppState, raw: &str) -> ApiResult<PathBuf> {
    let bad = |why: &str| ApiError::unprocessable("invalid_project", why.to_string());
    let raw = paths::trim_end_separators(raw.trim());
    if raw.is_empty() || !Path::new(raw).is_absolute() || paths::has_dot_segments(raw) {
        return Err(bad("Choose the project's folder."));
    }
    let dir = paths::canonicalize(Path::new(raw))
        .ok()
        .filter(|d| d.is_dir())
        .ok_or_else(|| bad("There is no such folder on this computer."))?;
    let reserved = crate::orchestration::projects::reserved(state);
    let kept = |p: &Path| reserved.iter().any(|r| paths::is_within(p, r));
    if kept(&dir) {
        return Err(bad(
            "That folder belongs to Claude Code or Mother Claude. It is not a project.",
        ));
    }
    let project = project_of(state, &dir);
    let folder = skills_in(&project);
    let leads = paths::leads_to(&folder).unwrap_or_else(|| folder.clone());
    if kept(&leads) {
        return Err(bad(
            "That is your home folder: its skills are the ones for every session. Choose \
             Everywhere instead.",
        ));
    }
    if !paths::is_within(&leads, &project) {
        return Err(bad(
            "The project's .claude folder is a link to another place. Add the skill there.",
        ));
    }
    Ok(folder)
}

/// The account whose directory a session of `account` reads its skills from:
/// a token account uses the Default's.
fn home_account(state: &AppState, account: &str) -> String {
    let own = state
        .accounts
        .homes()
        .into_iter()
        .any(|(id, _)| id == account);
    if own { account } else { DEFAULT_ID }.to_string()
}

/// A place by what it really is: a folder within a repository is that
/// repository, a token account the Default. As it was given when it is none.
fn settled(state: &AppState, place: &Place) -> Place {
    match place {
        Place::Project { project } => {
            let folder = project_folder(state, project).ok();
            let top = folder.as_deref().and_then(|f| f.parent()?.parent());
            let top = top.map(|t| t.to_string_lossy().into_owned());
            Place::Project {
                project: top.unwrap_or_else(|| project.clone()),
            }
        }
        Place::Everywhere { account: Some(id) } if state.accounts.home(id).is_some() => {
            Place::Everywhere {
                account: Some(home_account(state, id)),
            }
        }
        other => other.clone(),
    }
}

/// The folder a place's skills are in (it may not be there yet).
pub(crate) fn folder_of(state: &AppState, place: &Place) -> ApiResult<PathBuf> {
    match place {
        Place::Session { session } => live::folder(state, session),
        Place::Project { project } => project_folder(state, project),
        Place::Everywhere { account } => {
            let id = account.as_deref().unwrap_or(DEFAULT_ID);
            let home = state.accounts.home(id).ok_or_else(|| {
                ApiError::not_found("account_not_found", "There is no such account.")
            })?;
            if !home.base().is_dir() {
                return Err(ApiError::conflict(
                    "no_config_dir",
                    "Claude Code has no folder for this account yet. Sign in first.",
                ));
            }
            Ok(home.base().join("skills"))
        }
    }
}

// ─────────────────────────────── reading ───────────────────────────────

/// The start of a file, as text.
fn head(path: &Path, max: u64) -> String {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(max).read_to_end(&mut bytes));
    match read {
        Ok(_) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}

/// The skills in a folder, by name. What is hidden is none (Claude Code's
/// own trash), nor what claude.ai synced ([`synced_in`]).
pub fn rows(folder: &Path, prefix: &str) -> Vec<Row> {
    let mut out: Vec<Row> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            let dir = existing(folder, &name).ok()?;
            // A `SKILL.md` that is a link says nothing here (its folder may
            // be one): what it leads to may be no skill's.
            let main = dir.join(SKILL_MD);
            let own = std::fs::symlink_metadata(&main).is_ok_and(|m| m.is_file());
            let whole = own.then(|| head(&main, TEXT_MAX as u64));
            let said = text::read(&whole.unwrap_or_default());
            let (files, bytes, changed_at) = files::measure(&dir);
            Some(Row {
                command: format!("/{prefix}{}", said.name.as_deref().unwrap_or(&name)),
                linked: link_of(&dir),
                name,
                description: said.description,
                files,
                bytes,
                changed_at,
                by_itself: said.by_itself,
                by_hand: said.by_hand,
                loaded: None,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// How many skills claude.ai put into a config directory's folder.
fn synced_in(folder: &Path) -> usize {
    let dirs = |d: &Path| {
        let entries = std::fs::read_dir(d).into_iter().flatten().flatten();
        entries
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect::<Vec<_>>()
    };
    dirs(&folder.join(SYNCED))
        .iter()
        .flat_map(|bucket| dirs(bucket))
        .filter(|d| d.join(SKILL_MD).is_file())
        .count()
}

const PROGRAMS: [&str; 24] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "py",
    "js",
    "mjs",
    "cjs",
    "ts",
    "rb",
    "pl",
    "php",
    "ps1",
    "bat",
    "cmd",
    "exe",
    "dll",
    "so",
    "dylib",
    "jar",
    "lua",
    "r",
    "applescript",
    "command",
];

fn is_program(f: &File) -> bool {
    let ext = Path::new(&f.path).extension().and_then(|e| e.to_str());
    f.exec
        || f.bytes.starts_with(b"#!")
        || ext.is_some_and(|e| PROGRAMS.contains(&e.to_ascii_lowercase().as_str()))
}

fn is_text(bytes: &[u8]) -> bool {
    !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
}

/// Everything about a skill's files, as the person sees it.
pub fn look(name: &str, prefix: &str, content: &[File]) -> Look {
    let main = content.iter().find(|f| f.path == SKILL_MD);
    let whole = main.map_or(String::new(), |f| {
        String::from_utf8_lossy(&f.bytes).into_owned()
    });
    let said = text::read(&whole);
    let named = |wanted: &dyn Fn(&File) -> bool| -> Vec<String> {
        content
            .iter()
            .filter(|f| wanted(f))
            .map(|f| f.path.clone())
            .collect()
    };
    let last = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    let programs = named(&is_program);
    let secrets = named(&|f| crate::extension::upload::secret_file(&last(&f.path)));
    let own: Vec<String> = [&said.model, &said.effort]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let mut notes = Vec::new();
    let mut note = |there: bool, about: About, items: Vec<String>| {
        if there {
            notes.push(Note { about, items });
        }
    };
    note(!said.runs.is_empty(), About::Runs, said.runs.clone());
    note(said.hooks, About::Hooks, Vec::new());
    note(!said.tools.is_empty(), About::Tools, said.tools.clone());
    note(!said.unread.is_empty(), About::Unread, said.unread.clone());
    note(!programs.is_empty(), About::Programs, programs);
    note(!secrets.is_empty(), About::Secrets, secrets);
    note(said.hidden, About::Hidden, Vec::new());
    note(!own.is_empty(), About::Model, own);
    note(said.forked, About::Agent, Vec::new());
    note(
        said.description.is_empty(),
        About::NoDescription,
        Vec::new(),
    );
    Look {
        command: format!("/{prefix}{}", said.name.as_deref().unwrap_or(name)),
        name: name.to_string(),
        description: said.description,
        when: said.when,
        by_itself: said.by_itself,
        by_hand: said.by_hand,
        argument_hint: said.argument_hint,
        text: whole,
        files: content
            .iter()
            .map(|f| FileView {
                path: f.path.clone(),
                bytes: f.bytes.len() as u64,
                text: is_text(&f.bytes),
            })
            .collect(),
        bytes: content.iter().map(|f| f.bytes.len() as u64).sum(),
        notes,
        problem: files::check(content).err(),
        rev: files::rev(content),
        linked: None,
    }
}

/// One file of a skill as text: `None` for one that is none.
pub fn text_of(content: &[File], path: &str) -> ApiResult<Value> {
    let f = content.iter().find(|f| f.path == path).ok_or_else(|| {
        ApiError::not_found("file_not_found", "The skill has no such file any more.")
    })?;
    let text = is_text(&f.bytes).then(|| String::from_utf8_lossy(&f.bytes).into_owned());
    Ok(json!({ "path": f.path, "bytes": f.bytes.len(), "text": text }))
}

fn blocked(e: tokio::task::JoinError) -> ApiError {
    ApiError::internal(e.to_string())
}

/// Read a skill that is there: its content, and where its folder leads when
/// it is a link.
async fn content_of(
    state: &AppState,
    place: &Place,
    name: &str,
) -> ApiResult<(PathBuf, files::Content, Option<String>)> {
    let (st, place, name) = (state.clone(), place.clone(), name.to_string());
    tokio::task::spawn_blocking(move || {
        let dir = existing(&folder_of(&st, &place)?, &name)?;
        let content = files::read(&dir).map_err(|e| {
            ApiError::unprocessable(
                "skill_unreadable",
                format!("Could not read this skill: {e}"),
            )
        })?;
        let linked = link_of(&dir);
        Ok((dir, content, linked))
    })
    .await
    .map_err(blocked)?
}

/// `GET /api/skills/skill`: one skill with everything in it.
pub async fn look_at(state: &AppState, place: &Place, name: &str) -> ApiResult<Look> {
    let (_, content, linked) = content_of(state, place, name).await?;
    let mut look = look(name, place.prefix(), &content.files);
    let links = &content.links;
    look.problem = content.over.or(look.problem).or_else(|| {
        (!links.is_empty()).then(|| {
            format!(
                "It has links in it ({}), which are not followed.",
                links.join(", ")
            )
        })
    });
    look.linked = linked;
    Ok(look)
}

/// `GET /api/skills/file`: one file of a skill.
pub async fn file_at(state: &AppState, place: &Place, name: &str, path: &str) -> ApiResult<Value> {
    let (_, content, _) = content_of(state, place, name).await?;
    text_of(&content.files, path)
}

/// `GET /api/skills/files`: a skill's files whole, for another computer
/// (`{files: [{path, data, exec}]}`, as [`source::Source::Files`] takes
/// them).
pub async fn files_at(state: &AppState, place: &Place, name: &str) -> ApiResult<Value> {
    let (_, content, _) = content_of(state, place, name).await?;
    let problem = content.over.or_else(|| files::check(&content.files).err());
    if let Some(why) = problem {
        return Err(ApiError::unprocessable("invalid_skill", why));
    }
    let files: Vec<source::Sent> = content.files.iter().map(source::Sent::from).collect();
    Ok(json!({ "name": name, "files": files }))
}

/// The account whose sessions a config directory's skills are for.
fn everywhere_view(state: &AppState, id: &str, folder: &Path) -> Value {
    let account = state.accounts.get(id);
    let mut v = json!({
        "place": Place::Everywhere { account: Some(id.to_string()) },
        "account": id,
        "accountName": account.map(|a| a.name),
        "folder": folder.to_string_lossy(),
        "skills": rows(folder, ""),
    });
    let synced = synced_in(folder);
    if synced > 0 {
        v["synced"] = json!(synced);
    }
    v
}

fn project_view(project: &Path, skills: Vec<Row>) -> Value {
    let path = project.to_string_lossy();
    json!({
        "place": Place::Project { project: path.to_string() },
        "project": path,
        "name": project.file_name().map(|n| n.to_string_lossy()),
        "skills": skills,
    })
}

/// The projects among these folders a skill can be added to, each once, with
/// the folder of its skills: many folders are one project, and the ones
/// Claude Code made for a worktree are none of their own.
fn projects_in(
    state: &AppState,
    folders: &[crate::claude::model::ProjectInfo],
) -> Vec<(PathBuf, PathBuf)> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for p in folders {
        let project = project_of(state, Path::new(&p.path));
        if seen.contains(&project) || in_claude_worktree(&project) {
            continue;
        }
        seen.push(project.clone());
        if let Ok(folder) = project_folder(state, &project.to_string_lossy()) {
            out.push((project, folder));
        }
    }
    out
}

/// `GET /api/skills`: every skill Mother Claude can show, by where it
/// applies, the projects one can be added to, and what was changed lately.
pub async fn overview(state: &AppState) -> ApiResult<Value> {
    let folders = crate::server::routes::data::project_list(state).await;
    let sessions: BTreeMap<String, crate::claude::model::SessionSummary> = state
        .sessions()
        .await
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    let st = state.clone();
    tokio::task::spawn_blocking(move || {
        let everywhere: Vec<Value> = st
            .accounts
            .homes()
            .iter()
            .map(|(id, home)| everywhere_view(&st, id, &home.base().join("skills")))
            .collect();
        let all = projects_in(&st, &folders);
        let with_skills = all.iter().filter_map(|(project, folder)| {
            let skills = rows(folder, "");
            (!skills.is_empty()).then(|| project_view(project, skills))
        });
        let projects: Vec<Value> = with_skills.collect();
        let folders: Vec<_> = all.iter().map(|(p, _)| p.to_string_lossy()).collect();
        let sessions: Vec<Value> = live::sessions(&st)
            .into_iter()
            .map(|id| {
                let s = sessions.get(&id);
                json!({
                    "place": Place::Session { session: id.clone() },
                    "session": id,
                    "name": s.map(|s| s.name.clone()),
                    "projectName": s.map(|s| s.project_name.clone()),
                    "live": s.is_some_and(|s| s.live),
                    "skills": live::rows_of(&st, &id),
                })
            })
            .collect();
        json!({
            "everywhere": everywhere,
            "projects": projects,
            "folders": folders,
            "sessions": sessions,
            "changes": recent_changes(&st),
        })
    })
    .await
    .map_err(blocked)
}

fn in_claude_worktree(dir: &Path) -> bool {
    let parts: Vec<_> = dir.components().map(|c| c.as_os_str()).collect();
    parts
        .windows(2)
        .any(|w| w[0] == ".claude" && w[1] == "worktrees")
}

fn recent_changes(state: &AppState) -> Vec<Value> {
    let Some(root) = crate::claude::transfer::ops::undo_root(state) else {
        return Vec::new();
    };
    changes::recent(&root, CHANGES_SHOWN)
        .iter()
        .map(change_view)
        .collect()
}

/// A change as clients see it: never its steps (paths in our data folder).
fn change_view(c: &Change) -> Value {
    json!({
        "id": c.id,
        "at": c.at,
        "what": c.what,
        "name": c.name,
        "place": c.place,
        "from": c.from,
        "undoneAt": c.undone_at,
    })
}

/// `GET /api/sessions/{id}/skills`: what a session has of its own, and what
/// its project and its account give it.
pub async fn of_session(state: &AppState, id: &str) -> ApiResult<Value> {
    let s = state
        .find_session(id)
        .await
        .ok_or_else(|| ApiError::no_such_session(id))?;
    crate::chatgpt::claude_only(state, id, "Showing its skills")?;
    let refused = live::may_have(state, id).await.err();
    let account = crate::claude::summaries::acting_account(state, id);
    let (st, id, cwd) = (state.clone(), id.to_string(), s.cwd.clone());
    tokio::task::spawn_blocking(move || {
        let project = Path::new(&cwd);
        let project = project.is_dir().then(|| project_of(&st, project));
        let project = project.and_then(|p| {
            let folder = project_folder(&st, &p.to_string_lossy()).ok()?;
            Some(project_view(&p, rows(&folder, "")))
        });
        let home = st.accounts.home(&account);
        let everywhere = home.map(|h| {
            let folder = h.base().join("skills");
            everywhere_view(&st, &home_account(&st, &account), &folder)
        });
        json!({
            "own": {
                "place": Place::Session { session: id.clone() },
                "can": refused.is_none(),
                "why": refused.map(|e| e.message),
                "loading": live::loading(&st, &id),
                "skills": live::rows_of(&st, &id),
            },
            "project": project,
            "everywhere": everywhere,
        })
    })
    .await
    .map_err(blocked)
}

// ─────────────────────────────── changing ───────────────────────────────

/// What a change did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    /// What undoes it (`POST /api/skills/undo`).
    pub change: String,
    pub what: What,
    pub name: String,
    pub place: Place,
    /// Where it came from (a move or a copy).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Place>,
    /// A session's own: when the running session has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loading: Option<Value>,
}

fn undo_root(state: &AppState) -> ApiResult<PathBuf> {
    crate::claude::transfer::ops::undo_root(state).ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "no_data_dir",
            "Mother Claude has no data folder to keep an undo copy in.",
        )
    })
}

fn failed(e: std::io::Error) -> ApiError {
    ApiError::unprocessable("skill_not_written", format!("Nothing was changed: {e}"))
}

fn exists(place: &Place, name: &str) -> ApiError {
    ApiError::conflict(
        "skill_exists",
        format!("There is already a skill named {name} there."),
    )
    .with("name", name)
    .with("place", json!(place))
}

fn changed_since() -> ApiError {
    ApiError::conflict(
        "skill_changed",
        "The skill changed since you opened it. Look at it again first.",
    )
}

/// Run a change of files, one at a time, and tell everybody.
async fn change<T, F>(state: &AppState, run: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> ApiResult<T> + Send + 'static,
{
    let _one = state.skills.changing.lock().await;
    let st = state.clone();
    let done = tokio::task::spawn_blocking(move || run(&st))
        .await
        .map_err(blocked)?;
    state.broadcast(crate::state::ServerEvent::Skills);
    done
}

/// A skill to write.
struct New<'a> {
    what: What,
    name: &'a str,
    content: &'a [File],
    place: &'a Place,
    /// Where it comes from, when it was a skill already.
    from: Option<&'a Place>,
    /// Over the one that is there with its name.
    replace: bool,
}

/// Write a skill, then do what else belongs to the same change.
fn put(
    state: &AppState,
    new: New<'_>,
    then: impl FnOnce(&mut Work) -> std::io::Result<()>,
) -> ApiResult<Change> {
    let New {
        what, name, place, ..
    } = new;
    let folder = folder_of(state, place)?;
    let dir = folder.join(name);
    let there = std::fs::symlink_metadata(&dir).is_ok();
    if there && !new.replace {
        return Err(exists(place, name));
    }
    if let Place::Session { session } = place {
        live::make_pack(state, session).map_err(failed)?;
    }
    let what = if there && what == What::Added {
        What::Replaced
    } else {
        what
    };
    let mut work = Work::begin(&undo_root(state)?, what, name, place, new.from).map_err(failed)?;
    let old = if there { work.take(&dir) } else { Ok(()) };
    let steps = old
        .and_then(|()| work.put(&dir, new.content))
        .and_then(|()| then(&mut work));
    match steps {
        Ok(()) => Ok(work.done()),
        Err(e) => {
            work.give_up();
            Err(failed(e))
        }
    }
}

/// What a change did, once the sessions it is for were told.
async fn told(state: &AppState, change: Change) -> Done {
    let mut loading = None;
    for place in std::iter::once(&change.place).chain(&change.from) {
        if let Place::Session { session } = place {
            live::load(state, session, false).await;
            if *place == change.place {
                loading = Some(json!(live::loading(state, session)));
            }
        } else {
            live::reload_where(state, place);
        }
    }
    Done {
        change: change.id,
        what: change.what,
        name: change.name,
        place: change.place,
        from: change.from,
        loading,
    }
}

/// A session a skill is added to can have one of its own.
async fn check_target(state: &AppState, place: &Place) -> ApiResult<()> {
    match place {
        Place::Session { session } => live::may_have(state, session).await,
        _ => Ok(()),
    }
}

/// Add a skill that was read ([`source`]) at `place`, as `name`.
pub async fn add(
    state: &AppState,
    read: &str,
    index: usize,
    name: &str,
    place: &Place,
    replace: bool,
) -> ApiResult<Done> {
    check_new_name(name)?;
    check_target(state, place).await?;
    let found = state.skills.read.skill(read, index)?;
    if let Some(why) = found.problem.or_else(|| files::check(&found.files).err()) {
        return Err(ApiError::unprocessable("invalid_skill", why));
    }
    let content = named(found.files, name);
    let (at, to) = (place.clone(), name.to_string());
    let done = change(state, move |st| {
        let at = settled(st, &at);
        let new = New {
            what: What::Added,
            name: &to,
            content: &content,
            place: &at,
            from: None,
            replace,
        };
        put(st, new, |_| Ok(()))
    })
    .await?;
    Ok(told(state, done).await)
}

/// The files with `name` as the name the skill is called by.
fn named(mut files: Vec<File>, name: &str) -> Vec<File> {
    for f in files.iter_mut().filter(|f| f.path == SKILL_MD) {
        if let Ok(text) = std::str::from_utf8(&f.bytes) {
            f.bytes = text::with_name(text, name).into_bytes();
        }
    }
    files
}

/// Write a skill's `SKILL.md` over, when it still is the one that was read
/// (`rev`).
pub async fn edit(
    state: &AppState,
    place: &Place,
    name: &str,
    rev: &str,
    text: &str,
) -> ApiResult<Done> {
    if text.trim().is_empty() || text.len() > TEXT_MAX {
        return Err(ApiError::unprocessable(
            "invalid_skill",
            "A SKILL.md is a text of at most 256 KB.",
        ));
    }
    let (at, of, rev, text) = (
        place.clone(),
        name.to_string(),
        rev.to_string(),
        text.to_string(),
    );
    let done = change(state, move |st| {
        let dir = existing(&folder_of(st, &at)?, &of)?;
        if let Some(to) = link_of(&dir) {
            return Err(linked(&to));
        }
        let now = files::read(&dir).map_err(failed)?;
        if files::rev(&now.files) != rev {
            return Err(changed_since());
        }
        let mut work =
            Work::begin(&undo_root(st)?, What::Edited, &of, &at, None).map_err(failed)?;
        match work.write(&dir.join(SKILL_MD), text.as_bytes()) {
            Ok(()) => Ok(work.done()),
            Err(e) => {
                work.give_up();
                Err(failed(e))
            }
        }
    })
    .await?;
    Ok(told(state, done).await)
}

fn linked(to: &str) -> ApiError {
    ApiError::conflict(
        "skill_linked",
        format!("This skill is a link to {to}. Change it there, or make a copy."),
    )
}

/// Make a skill apply somewhere else: moved there, or copied with `keep`.
pub async fn move_to(
    state: &AppState,
    from: &Place,
    name: &str,
    to: &Place,
    keep: bool,
    replace: bool,
) -> ApiResult<Done> {
    check_target(state, to).await?;
    let (from, of, to) = (from.clone(), name.to_string(), to.clone());
    let done = change(state, move |st| {
        let (from, to) = (settled(st, &from), settled(st, &to));
        let folder = folder_of(st, &from)?;
        let dir = existing(&folder, &of)?;
        if paths::same_dir(&folder, &folder_of(st, &to)?) {
            return Err(ApiError::conflict("same_place", "It is there already."));
        }
        if let Some(to) = link_of(&dir).filter(|_| !keep) {
            return Err(linked(&to));
        }
        let content = files::read(&dir).map_err(failed)?;
        let problem = content.over.or_else(|| {
            let first = content.links.first();
            first.map(|l| format!("It has links in it ({l}). Move it by hand."))
        });
        // A copy leaves these out; a move would take them away.
        if !keep && !content.skipped.is_empty() {
            return Err(ApiError::conflict(
                "skill_holds_more",
                format!(
                    "Its folder also holds {}, which does not go along. Keep it where it is too, \
                     or move it by hand.",
                    content.skipped.join(", ")
                ),
            ));
        }
        if let Some(why) = problem.or_else(|| files::check(&content.files).err()) {
            return Err(ApiError::unprocessable("invalid_skill", why));
        }
        let new = New {
            what: if keep { What::Copied } else { What::Moved },
            name: &of,
            content: &content.files,
            place: &to,
            from: Some(&from),
            replace,
        };
        put(st, new, |work| if keep { Ok(()) } else { work.take(&dir) })
    })
    .await?;
    Ok(told(state, done).await)
}

/// Take a skill away (a linked one: its link).
pub async fn remove(state: &AppState, place: &Place, name: &str) -> ApiResult<Done> {
    let (at, of) = (place.clone(), name.to_string());
    let done = change(state, move |st| {
        let dir = existing(&folder_of(st, &at)?, &of)?;
        let mut work =
            Work::begin(&undo_root(st)?, What::Removed, &of, &at, None).map_err(failed)?;
        match work.take(&dir) {
            Ok(()) => Ok(work.done()),
            Err(e) => {
                work.give_up();
                Err(failed(e))
            }
        }
    })
    .await?;
    Ok(told(state, done).await)
}

/// Take a change back — where it was made: a project's folder or a session
/// that is gone is not made again for it.
pub async fn undo(state: &AppState, id: &str) -> ApiResult<Done> {
    let gone = |why: &str| ApiError::conflict("undo_gone", why.to_string());
    let (st, of) = (state.clone(), id.to_string());
    let kept = tokio::task::spawn_blocking(move || changes::get(&undo_root(&st).ok()?, &of));
    let kept = kept.await.map_err(blocked)?;
    // (What a copy was made of is not touched: it may be gone.)
    let from = |c: &&Change| c.what == What::Moved;
    let places: Vec<Place> = kept
        .iter()
        .map(|c| &c.place)
        .chain(kept.iter().filter(from).filter_map(|c| c.from.as_ref()))
        .cloned()
        .collect();
    for place in &places {
        if let Place::Session { session } = place {
            let known = state.find_session(session).await.is_some()
                || state.index.session_files(session).is_some();
            if !known {
                return Err(gone(
                    "The session it was in is gone, so this cannot be undone.",
                ));
            }
        }
    }
    let id = id.to_string();
    let done = change(state, move |st| {
        let steps = kept.map(|c| c.steps).unwrap_or_default();
        let mut folders = Vec::new();
        for place in &places {
            folders.push(folder_of(st, place).map_err(|e| {
                gone(&format!(
                    "Where it was cannot be used any more: {}",
                    e.message
                ))
            })?);
        }
        let there = |s: &changes::Step| {
            let at = s.folder();
            at.is_some_and(|d| folders.iter().any(|f| paths::same_here(f, d)))
        };
        if !steps.iter().all(there) {
            return Err(gone("Where it was is another folder now."));
        }
        changes::undo(&undo_root(st)?, &id).map_err(|e| {
            let code = match e {
                NoUndo::Gone => "undo_gone",
                NoUndo::Already => "already_undone",
                NoUndo::Changed => "skill_changed",
                NoUndo::Taken => "skill_exists",
                NoUndo::Io(_) => "undo_failed",
            };
            ApiError::conflict(code, e.to_string())
        })
    })
    .await?;
    Ok(told(state, done).await)
}

/// A session id a place names, when it is one.
pub(crate) fn check_session(id: &str) -> ApiResult<()> {
    if ids::is_uuid(id) {
        return Ok(());
    }
    Err(ApiError::unprocessable(
        "invalid_session_id",
        "Only Claude Code sessions (UUID ids) can have skills of their own.",
    ))
}
