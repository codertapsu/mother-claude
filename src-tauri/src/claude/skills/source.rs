//! Where a new skill comes from (docs/SKILLS.md "Adding one"): files the
//! person chose on the device they are at, a `.zip` or `.skill` file, a
//! public repository on GitHub, or what they write in the app.
//!
//! Whatever it is, it is read here first and held in memory for half an hour
//! ([`Shelf`]): the person sees all of it, and what they saw is what is
//! added. Nothing is unpacked to disk, no link is followed, no git runs: a
//! repository is GitHub's own archive of it, from GitHub's address only.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read as _};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::files::{self, File, BYTES_MAX, FILES_MAX, SKILL_MD};
use super::{look, name_from, text, Look, TEXT_MAX};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// How long what was read is held, and how many reads.
const KEPT: Duration = Duration::from_secs(30 * 60);
const READS_MAX: usize = 3;
/// Everything one read may hold.
const READ_MAX: u64 = 40 * 1024 * 1024;
/// The skills one read offers.
const SKILLS_MAX: usize = 200;
/// A repository's archive, as it comes and unpacked.
const ARCHIVE_MAX: usize = 64 * 1024 * 1024;
const UNPACKED_MAX: u64 = 1024 * 1024 * 1024;
/// The entries of an archive that are looked at.
const ENTRIES_MAX: usize = 100_000;
const FETCH_TIMEOUT: Duration = Duration::from_secs(90);

const GITHUB: &str = "https://codeload.github.com";

/// A file sent by a client, or to one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    /// Its path, with the folders it was chosen with.
    pub path: String,
    /// Base64.
    pub data: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exec: bool,
}

impl From<&File> for Sent {
    fn from(f: &File) -> Self {
        Self {
            path: f.path.clone(),
            data: base64::engine::general_purpose::STANDARD.encode(&f.bytes),
            exec: f.exec,
        }
    }
}

impl Sent {
    /// The file it is. `Err`: its content is no base64.
    pub fn file(&self) -> Result<File, String> {
        let bytes = base64::engine::general_purpose::STANDARD.decode(self.data.trim());
        let bytes = bytes.map_err(|_| format!("{} came damaged", self.path))?;
        Ok(File {
            path: self.path.replace('\\', "/").trim_matches('/').to_string(),
            // Neither a browser nor Windows says which files may be run: their
            // first line does.
            exec: self.exec || bytes.starts_with(b"#!"),
            bytes,
        })
    }
}

/// What to read a skill from.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "from", rename_all = "camelCase")]
pub enum Source {
    /// Files or a folder chosen on the person's device.
    Files {
        files: Vec<Sent>,
        /// For a `SKILL.md` chosen alone.
        #[serde(default)]
        name: Option<String>,
    },
    /// A `.zip` or `.skill` file (base64).
    Zip {
        data: String,
        /// The file's own name.
        #[serde(default)]
        name: String,
    },
    /// A public repository on GitHub, or a folder in one.
    Github { link: String },
    /// Written in the app.
    Written {
        name: String,
        description: String,
        instructions: String,
    },
}

/// A skill that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The name it would get (its own, else its folder's); it may not be one
    /// a skill can have.
    pub name: String,
    /// Its folder in what was read (empty: the top).
    pub at: String,
    pub files: Vec<File>,
    /// What was not taken along: links, what tools left behind.
    pub left_out: Vec<String>,
    pub problem: Option<String>,
}

#[derive(Debug)]
struct Read {
    id: String,
    at: Instant,
    found: Vec<Found>,
}

/// What was read and may be added.
#[derive(Debug, Default)]
pub struct Shelf {
    reads: Mutex<Vec<Read>>,
    /// Stands in for GitHub (tests).
    github: Mutex<Option<String>>,
}

impl Shelf {
    fn lock(&self) -> MutexGuard<'_, Vec<Read>> {
        let mut reads = self.reads.lock().unwrap_or_else(|p| p.into_inner());
        reads.retain(|r| r.at.elapsed() < KEPT);
        reads
    }

    /// Another address for GitHub's archives (tests only).
    pub fn use_github(&self, base: &str) {
        *self.github.lock().unwrap_or_else(|p| p.into_inner()) = Some(base.to_string());
    }

    fn github(&self) -> String {
        let named = self.github.lock().unwrap_or_else(|p| p.into_inner());
        named.clone().unwrap_or_else(|| GITHUB.to_string())
    }

    fn hold(&self, found: Vec<Found>) -> String {
        let id = crate::server::auth::random_token("rd_");
        let mut reads = self.lock();
        while reads.len() >= READS_MAX {
            reads.remove(0);
        }
        reads.push(Read {
            id: id.clone(),
            at: Instant::now(),
            found,
        });
        id
    }

    /// One skill of a read.
    pub(super) fn skill(&self, id: &str, index: usize) -> ApiResult<Found> {
        let reads = self.lock();
        let read = reads.iter().find(|r| r.id == id);
        read.and_then(|r| r.found.get(index))
            .cloned()
            .ok_or_else(|| {
                ApiError::not_found(
                    "read_gone",
                    "What was read is no longer held here. Read it again.",
                )
            })
    }

    /// One skill of a read, with everything in it.
    pub fn look(&self, id: &str, index: usize) -> ApiResult<Value> {
        let found = self.skill(id, index)?;
        let mut v = json!(view(&found));
        v["leftOut"] = json!(found.left_out);
        v["at"] = json!(found.at);
        Ok(v)
    }

    /// One file of one, as text.
    pub fn file(&self, id: &str, index: usize, path: &str) -> ApiResult<Value> {
        super::text_of(&self.skill(id, index)?.files, path)
    }
}

fn view(found: &Found) -> Look {
    let mut look = look(&found.name, "", &found.files);
    look.problem = found.problem.clone().or(look.problem);
    look
}

// ─────────────────────────────── reading ───────────────────────────────

/// The skills found, and how many more there are.
type Harvest = (Vec<Found>, usize);

fn invalid(why: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_source", why)
}

fn decode(data: &str) -> ApiResult<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| invalid("The file could not be read: it is not valid base64."))
}

/// Read what a source holds: `{read, skills: [{index, name, at, …}], more}`.
/// Nothing is added yet.
pub async fn read(state: &AppState, source: Source) -> ApiResult<Value> {
    let blocking = |run: Box<dyn FnOnce() -> ApiResult<Harvest> + Send>| async {
        tokio::task::spawn_blocking(run)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
    };
    let (found, more) = match source {
        Source::Github { link } => {
            let link = parse_link(&link).map_err(invalid)?;
            from_github(state, link).await?
        }
        Source::Files { files, name } => {
            blocking(Box::new(move || from_files(files, name))).await?
        }
        Source::Zip { data, name } => {
            blocking(Box::new(move || from_zip(decode(&data)?, &name))).await?
        }
        Source::Written {
            name,
            description,
            instructions,
        } => (vec![written(&name, &description, &instructions)?], 0),
    };
    if found.is_empty() {
        return Err(ApiError::unprocessable(
            "no_skill",
            "There is no skill in it: a skill is a folder with a file named SKILL.md.",
        ));
    }
    let skills: Vec<Value> = found
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let l = view(f);
            json!({
                "index": index,
                "name": l.name,
                "at": f.at,
                "description": l.description,
                "files": l.files.len(),
                "bytes": l.bytes,
                "problem": l.problem,
            })
        })
        .collect();
    let read = state.skills.read.hold(found);
    Ok(json!({ "read": read, "skills": skills, "more": more }))
}

fn written(name: &str, description: &str, instructions: &str) -> ApiResult<Found> {
    super::check_new_name(name)?;
    if description.trim().is_empty() {
        return Err(invalid(
            "Say what the skill is for: Claude reads that to know when to use it.",
        ));
    }
    if instructions.trim().is_empty() {
        return Err(invalid("Write what Claude should do."));
    }
    let text = text::compose(name, description, instructions);
    if text.len() > TEXT_MAX {
        return Err(invalid("That is too long for a skill (256 KB at most)."));
    }
    Ok(Found {
        name: name.to_string(),
        at: String::new(),
        files: vec![File {
            path: SKILL_MD.into(),
            bytes: text.into_bytes(),
            exec: false,
        }],
        left_out: Vec::new(),
        problem: None,
    })
}

fn from_files(sent: Vec<Sent>, name: Option<String>) -> ApiResult<Harvest> {
    if sent.len() > ENTRIES_MAX {
        return Err(invalid("Those are too many files."));
    }
    let read = |s: &Sent| s.file().map_err(|e| invalid(format!("{e}.")));
    let mut files = sent.iter().map(read).collect::<ApiResult<Vec<File>>>()?;
    // One Markdown file alone is a skill's text, whatever it is called.
    if let [only] = files.as_mut_slice() {
        let (folder, file) = only.path.rsplit_once('/').unwrap_or(("", &only.path));
        let stem = file
            .strip_suffix(".md")
            .or_else(|| file.strip_suffix(".MD"));
        if let Some(stem) = stem {
            let called = match (folder, stem.eq_ignore_ascii_case("skill")) {
                ("", true) => name.clone().unwrap_or_default(),
                ("", false) => stem.to_string(),
                (folder, _) => folder.to_string(),
            };
            only.path = match called.is_empty() {
                true => SKILL_MD.to_string(),
                false => format!("{called}/{SKILL_MD}"),
            };
        }
    }
    let listed: Vec<Listed> = files
        .iter()
        .map(|f| Listed {
            path: f.path.clone(),
            size: f.bytes.len() as u64,
            exec: f.exec,
            link: false,
        })
        .collect();
    let mut plans = plan(&listed, "", name.as_deref().unwrap_or_default());
    let more = shorten(&mut plans);
    let mut all: HashMap<usize, Vec<u8>> = files.into_iter().map(|f| f.bytes).enumerate().collect();
    Ok((assemble(plans, &listed, &mut all), more))
}

fn from_zip(bytes: Vec<u8>, file: &str) -> ApiResult<Harvest> {
    let broken = |e: zip::result::ZipError| invalid(format!("The file is not a readable zip: {e}"));
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(broken)?;
    if zip.len() > ENTRIES_MAX {
        return Err(invalid("The zip holds too many files."));
    }
    // One entry for each place in the zip, so that a place names its file.
    let mut listed = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(broken)?;
        let name = f.name().map_err(broken)?.replace('\\', "/");
        listed.push(Listed {
            path: match f.is_dir() {
                true => String::new(),
                false => name.trim_matches('/').to_string(),
            },
            size: f.size(),
            exec: f.unix_mode().is_some_and(|m| m & 0o111 != 0),
            link: f.is_symlink(),
        });
    }
    let stem = file.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
    let mut plans = plan(&listed, "", stem);
    let more = shorten(&mut plans);
    let mut all = HashMap::new();
    // What a zip says of a file's size may be wrong: what is unpacked counts.
    let mut room = READ_MAX;
    for p in &mut plans {
        for (i, _) in p.wanted.clone() {
            let mut bytes = Vec::new();
            let limit = room.min(BYTES_MAX) + 1;
            let read = zip.by_index(i).map_err(|e| e.to_string()).and_then(|f| {
                f.take(limit)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())
            });
            if let Err(e) = read {
                p.problem = Some(format!("{}: could not be read ({e}).", listed[i].path));
            }
            if bytes.len() as u64 >= limit {
                p.problem = Some(files::too_big());
                bytes.clear();
            }
            room -= bytes.len() as u64;
            all.insert(i, bytes);
        }
    }
    Ok((assemble(plans, &listed, &mut all), more))
}

// ─────────────────────────────── the skills in it ───────────────────────────────

/// An entry of what is read, before its content.
#[derive(Debug, Clone, Default)]
struct Listed {
    /// `/` between its parts; empty for a folder.
    path: String,
    size: u64,
    exec: bool,
    link: bool,
}

/// One skill's part of it: the entries it is made of and their paths in the
/// skill.
#[derive(Debug, Default)]
struct Plan {
    name: String,
    at: String,
    wanted: Vec<(usize, String)>,
    left_out: Vec<String>,
    problem: Option<String>,
}

/// At most [`SKILLS_MAX`] of them; how many more there were.
fn shorten(plans: &mut Vec<Plan>) -> usize {
    let more = plans.len().saturating_sub(SKILLS_MAX);
    plans.truncate(SKILLS_MAX);
    more
}

/// `path` below `folder` (empty: the top).
fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    if folder.is_empty() {
        return Some(path);
    }
    path.strip_prefix(folder)?.strip_prefix('/')
}

fn is_skill_md(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or(path);
    last.eq_ignore_ascii_case(SKILL_MD)
}

/// The skills in what was listed, below `under`: each folder with a
/// `SKILL.md`. One inside another belongs to that one — but not to the top:
/// a repository that is a skill may hold others too.
fn plan(listed: &[Listed], under: &str, fallback: &str) -> Vec<Plan> {
    let mut folders: Vec<&str> = listed
        .iter()
        .filter(|l| !l.link && is_skill_md(&l.path) && below(&l.path, under).is_some())
        .filter(|l| !files::holds_litter(&l.path))
        .map(|l| l.path.rsplit_once('/').map_or("", |(f, _)| f))
        .collect();
    folders.sort_unstable();
    folders.dedup();
    let top = |f: &str| f == under;
    let nested = |f: &str| {
        let mut outer = folders.iter().filter(|o| !top(o) && **o != f);
        outer.any(|o| below(f, o).is_some())
    };
    let own: Vec<&str> = folders.iter().copied().filter(|f| !nested(f)).collect();
    let mut total = 0;
    own.into_iter()
        .map(|folder| {
            let mut p = plan_one(listed, folder);
            let last = folder.rsplit('/').next().unwrap_or_default();
            p.name = if last.is_empty() { fallback } else { last }.to_string();
            let size: u64 = p.wanted.iter().map(|(i, _)| listed[*i].size).sum();
            total += size;
            if total > READ_MAX && p.problem.is_none() {
                p.problem = Some(
                    "Together these skills are too much to read at once. Give the link to this \
                     skill's own folder."
                        .into(),
                );
            }
            if p.problem.is_some() {
                // Its text all the same, to see what it is.
                p.wanted
                    .retain(|(i, to)| to == SKILL_MD && listed[*i].size <= TEXT_MAX as u64);
            }
            p
        })
        .collect()
}

fn plan_one(listed: &[Listed], folder: &str) -> Plan {
    let mut p = Plan {
        at: folder.to_string(),
        ..Plan::default()
    };
    let mut bytes = 0;
    for (i, l) in listed.iter().enumerate() {
        let Some(path) = below(&l.path, folder).filter(|p| !p.is_empty()) else {
            continue;
        };
        if files::holds_litter(path) || l.link {
            // The folder a tool left, not each file in it.
            let named = path
                .split_inclusive('/')
                .scan(false, |done, part| {
                    let out = (!*done).then_some(part);
                    *done |= files::is_litter(part.trim_end_matches('/'));
                    out
                })
                .collect::<String>();
            if !p.left_out.contains(&named) && p.left_out.len() < 50 {
                p.left_out.push(named);
            }
            continue;
        }
        let to = if !path.contains('/') && is_skill_md(path) {
            SKILL_MD.to_string()
        } else {
            path.to_string()
        };
        bytes += l.size;
        p.wanted.push((i, to));
    }
    if p.wanted.len() > FILES_MAX {
        p.problem = Some(format!(
            "It has {} files; a skill can have {FILES_MAX}.",
            p.wanted.len()
        ));
    } else if bytes > BYTES_MAX {
        p.problem = Some(files::too_big());
    }
    p
}

/// The skills with their files, taken from `all` by their place.
fn assemble(plans: Vec<Plan>, listed: &[Listed], all: &mut HashMap<usize, Vec<u8>>) -> Vec<Found> {
    plans
        .into_iter()
        .map(|p| {
            let mut files: Vec<File> = p
                .wanted
                .iter()
                .map(|(i, to)| File {
                    path: to.clone(),
                    // (The top skill holds the others' files too.)
                    bytes: all.get(i).cloned().unwrap_or_default(),
                    exec: listed[*i].exec,
                })
                .collect();
            files.sort_by(|a, b| a.path.cmp(&b.path));
            let main = files.iter().find(|f| f.path == SKILL_MD);
            let said = main.map(|f| text::read(&String::from_utf8_lossy(&f.bytes)));
            let called = said.and_then(|s| s.name).and_then(|n| name_from(&n));
            Found {
                name: called.or_else(|| name_from(&p.name)).unwrap_or_default(),
                at: p.at,
                files,
                left_out: p.left_out,
                problem: p.problem,
            }
        })
        .collect()
}

// ─────────────────────────────── GitHub ───────────────────────────────

/// A repository on GitHub and what is meant in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Link {
    pub owner: String,
    pub repo: String,
    /// What follows `tree/` or `blob/`: a branch, tag or commit and a path,
    /// which only GitHub can tell apart (a branch may have a `/` in it).
    pub rest: Vec<String>,
    /// A folder, on the default branch.
    pub path: String,
    /// One skill by its name.
    pub skill: Option<String>,
}

/// What a person pastes: a GitHub address (the repository's, a folder's, a
/// `SKILL.md`'s), `owner/repo`, `owner/repo@skill`, a skills.sh address, or
/// the whole `npx skills add …` line.
pub fn parse_link(raw: &str) -> Result<Link, String> {
    let help =
        "Give a GitHub address, such as https://github.com/anthropics/skills, or owner/repo.";
    let mut words = raw.split_whitespace().peekable();
    while words
        .next_if(|w| {
            matches!(
                *w,
                "npx" | "bunx" | "pnpm" | "dlx" | "skills" | "add" | "-y"
            )
        })
        .is_some()
    {}
    let first = words.next().ok_or(help)?;
    let mut skill = None;
    while let Some(w) = words.next() {
        if matches!(w, "--skill" | "-s") {
            skill = words.next().map(str::to_string);
        }
    }
    let clean = first.split(['?', '#']).next().unwrap_or(first);
    let ssh = clean.strip_prefix("git@github.com:");
    let web = clean
        .strip_prefix("https://")
        .or_else(|| clean.strip_prefix("http://"));
    let (host, path) = match (ssh, web) {
        (Some(path), _) => ("github.com", path),
        (None, Some(rest)) => rest.split_once('/').ok_or(help)?,
        (None, None) => match clean.strip_prefix("github.com/") {
            Some(path) => ("github.com", path),
            None => ("", clean),
        },
    };
    let mut parts: Vec<String> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| percent(p).ok_or_else(|| help.to_string()))
        .collect::<Result<_, _>>()?;
    if parts.len() < 2 {
        return Err(help.into());
    }
    let rest = parts.split_off(2);
    let (owner, mut repo) = (parts.remove(0), parts.remove(0));
    if let Some((r, s)) = repo.clone().split_once('@') {
        (repo, skill) = (r.to_string(), Some(s.to_string()));
    }
    repo = repo.strip_suffix(".git").unwrap_or(&repo).to_string();
    let mut link = Link {
        owner,
        repo,
        skill,
        ..Link::default()
    };
    match host.trim_start_matches("www.") {
        "github.com" => match rest.split_first() {
            None => {}
            Some((kind, rest)) if kind == "tree" || kind == "blob" => link.rest = rest.to_vec(),
            Some(_) => return Err("That page of GitHub is no folder. Open the skill's folder there and copy its address.".into()),
        },
        "raw.githubusercontent.com" => {
            let heads = rest.starts_with(&["refs".to_string(), "heads".to_string()]);
            link.rest = rest[if heads { 2 } else { 0 }..].to_vec();
        }
        "skills.sh" => link.skill = rest.first().cloned().or(link.skill),
        "" => link.path = rest.join("/"),
        _ => return Err("Only GitHub is read from here. For another place, download the skill and choose its folder.".into()),
    }
    let last_is_file = |p: &Vec<String>| p.last().is_some_and(|l| is_skill_md(l));
    if last_is_file(&link.rest) {
        link.rest.pop();
    }
    let word = |s: &str, more: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || more.contains(c))
    };
    let safe = |p: &str| p.split('/').all(|p| !matches!(p, "." | ".."));
    let fine = word(&link.owner, "")
        && word(&link.repo, "._")
        && !matches!(link.repo.as_str(), "." | "..")
        && link.rest.iter().all(|p| safe(p))
        && safe(&link.path);
    if fine {
        Ok(link)
    } else {
        Err(help.into())
    }
}

/// A part of an address without its `%20`s; `None` for one that hides a
/// separator or is no text.
fn percent(part: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = part.as_bytes();
    while let Some((&b, more)) = rest.split_first() {
        if b == b'%' {
            let hex = std::str::from_utf8(more.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &more[2..];
        } else {
            bytes.push(b);
            rest = more;
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    let plain = |c: char| !c.is_control() && !matches!(c, '/' | '\\');
    text.chars().all(plain).then_some(text)
}

impl Link {
    /// The branches, tags or commits it may mean, each with the path behind
    /// it: the shortest first.
    fn candidates(&self) -> Vec<(String, String)> {
        if self.rest.is_empty() {
            return vec![("HEAD".into(), self.path.clone())];
        }
        (1..=self.rest.len().min(4))
            .map(|n| (self.rest[..n].join("/"), self.rest[n..].join("/")))
            .collect()
    }
}

async fn from_github(state: &AppState, link: Link) -> ApiResult<Harvest> {
    let base = state.skills.read.github();
    let client = client(&base)?;
    let mut there = false;
    for (reference, path) in link.candidates() {
        let Some(archive) = fetch(&client, &base, &link, &reference).await? else {
            continue;
        };
        there = true;
        let (repo, skill) = (link.repo.clone(), link.skill.clone());
        let found =
            tokio::task::spawn_blocking(move || from_tar(&archive, &path, &repo, skill.as_deref()))
                .await
                .map_err(|e| ApiError::internal(e.to_string()))??;
        // A shorter name may be a tag's, without that folder: the branch
        // meant comes next.
        if !found.0.is_empty() {
            return Ok(found);
        }
    }
    if there {
        return Ok((Vec::new(), 0));
    }
    Err(ApiError::not_found(
        "repository_not_found",
        format!(
            "GitHub has no public repository {}/{} with that branch. For a private one, choose \
             the skill's folder on your computer.",
            link.owner, link.repo
        ),
    ))
}

fn client(base: &str) -> ApiResult<reqwest::Client> {
    // Sent on only within GitHub (a repository that got another name).
    let host = |u: &reqwest::Url| u.host_str().map(str::to_string);
    let own = reqwest::Url::parse(base).ok().and_then(|u| host(&u));
    let policy = reqwest::redirect::Policy::custom(move |a| {
        let to = host(a.url());
        let github = a.url().scheme() == "https"
            && matches!(to.as_deref(), Some("codeload.github.com" | "github.com"));
        if a.previous().len() > 4 || !(github || to == own) {
            a.stop()
        } else {
            a.follow()
        }
    });
    reqwest::Client::builder()
        .user_agent("mother-claude")
        .connect_timeout(Duration::from_secs(15))
        .timeout(FETCH_TIMEOUT)
        .redirect(policy)
        .build()
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// GitHub's archive of a repository; `None` when there is no such one, or no
/// such branch.
async fn fetch(
    client: &reqwest::Client,
    base: &str,
    link: &Link,
    reference: &str,
) -> ApiResult<Option<Vec<u8>>> {
    let away = |why: String| {
        ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "github_unreachable",
            format!("GitHub could not be read: {why}"),
        )
    };
    let mut url = reqwest::Url::parse(base).map_err(|e| ApiError::internal(e.to_string()))?;
    if let Ok(mut path) = url.path_segments_mut() {
        path.extend([link.owner.as_str(), link.repo.as_str(), "tar.gz"]);
        path.extend(reference.split('/'));
    }
    let sent = client.get(url).send().await;
    let mut answer = sent.map_err(|e| away(e.without_url().to_string()))?;
    let status = answer.status().as_u16();
    if status == 404 {
        return Ok(None);
    }
    if status != 200 {
        return Err(away(format!("it answered {status}. Try again in a while.")));
    }
    let mut out = Vec::new();
    while let Some(chunk) = answer
        .chunk()
        .await
        .map_err(|e| away(e.without_url().to_string()))?
    {
        if out.len() + chunk.len() > ARCHIVE_MAX {
            return Err(too_large());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(Some(out))
}

fn too_large() -> ApiError {
    invalid(
        "This repository is too large to read from here. Download the skill's folder and choose \
         it instead.",
    )
}

/// The skills in GitHub's archive of a repository, below `under` — the one
/// called `skill`, when there is one. Gone through twice: what there is, then
/// the files that are wanted.
fn from_tar(archive: &[u8], under: &str, repo: &str, skill: Option<&str>) -> ApiResult<Harvest> {
    let mut listed: Vec<Listed> = Vec::new();
    each(archive, |_, path, entry| {
        let kind = entry.header().entry_type();
        let mode = entry.header().mode().unwrap_or(0);
        listed.push(Listed {
            path: match kind.is_file() || kind.is_symlink() || kind.is_hard_link() {
                true => path,
                false => String::new(),
            },
            size: entry.size(),
            exec: mode & 0o111 != 0,
            link: !kind.is_file(),
        });
        Ok(())
    })?;
    let mut plans = plan(&listed, under.trim_matches('/'), repo);
    // By its folder first: a repository may hold more than are read.
    let is = |name: &str| skill.is_some_and(|s| s.eq_ignore_ascii_case(name));
    let folder = |p: &Plan| is(p.at.rsplit('/').next().unwrap_or_default());
    if plans.iter().any(folder) {
        plans.retain(folder);
    }
    let more = shorten(&mut plans);
    let wanted: HashSet<usize> = plans
        .iter()
        .flat_map(|p| p.wanted.iter().map(|(i, _)| *i))
        .collect();
    let mut all = HashMap::new();
    each(archive, |i, _, entry| {
        if wanted.contains(&i) {
            let mut bytes = Vec::new();
            entry.take(BYTES_MAX + 1).read_to_end(&mut bytes)?;
            all.insert(i, bytes);
        }
        Ok(())
    })?;
    let mut found = assemble(plans, &listed, &mut all);
    if found.iter().any(|f| is(&f.name)) {
        found.retain(|f| is(&f.name));
        return Ok((found, 0));
    }
    Ok((found, more))
}

type Entry<'a, 'b> = tar::Entry<'a, std::io::Take<flate2::read::GzDecoder<&'b [u8]>>>;

/// Every entry of the archive, with its path in the repository.
fn each<'b>(
    archive: &'b [u8],
    mut on: impl FnMut(usize, String, &mut Entry<'_, 'b>) -> std::io::Result<()>,
) -> ApiResult<()> {
    let broken = |e: std::io::Error| invalid(format!("GitHub's archive could not be read: {e}"));
    let unpacked = flate2::read::GzDecoder::new(archive).take(UNPACKED_MAX);
    let mut tar = tar::Archive::new(unpacked);
    for (i, entry) in tar.entries().map_err(broken)?.enumerate() {
        if i >= ENTRIES_MAX {
            return Err(too_large());
        }
        let mut entry = entry.map_err(broken)?;
        // Its first folder is the repository and the commit.
        let whole = String::from_utf8_lossy(&entry.path_bytes()).replace('\\', "/");
        let path = whole.split_once('/').map_or("", |(_, p)| p);
        let path = path.trim_matches('/').to_string();
        on(i, path, &mut entry).map_err(broken)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(raw: &str) -> Link {
        parse_link(raw).unwrap_or_else(|e| panic!("{raw}: {e}"))
    }

    fn sent(path: &str, text: &str) -> Sent {
        Sent::from(&File {
            path: path.into(),
            bytes: text.into(),
            exec: false,
        })
    }

    const SKILL: &str = "---\nname: pdf\ndescription: Forms\n---\nDo it.\n";

    #[test]
    fn a_link_is_read_however_it_was_copied() {
        for raw in [
            "https://github.com/anthropics/skills",
            "https://github.com/anthropics/skills/",
            "https://github.com/anthropics/skills.git",
            "https://www.github.com/anthropics/skills?tab=readme-ov-file#readme",
            "github.com/anthropics/skills",
            "git@github.com:anthropics/skills.git",
            " anthropics/skills ",
            "npx skills add anthropics/skills",
        ] {
            let l = link(raw);
            assert_eq!(
                (l.owner.as_str(), l.repo.as_str()),
                ("anthropics", "skills"),
                "{raw}"
            );
            assert_eq!(
                l.candidates(),
                [("HEAD".to_string(), String::new())],
                "{raw}"
            );
            assert_eq!(l.skill, None, "{raw}");
        }
        let folder = link("https://github.com/a/b/tree/main/skills/my%20pdf");
        assert_eq!(
            folder.candidates()[0],
            ("main".into(), "skills/my pdf".into())
        );
        assert_eq!(
            folder.candidates()[1],
            ("main/skills".into(), "my pdf".into())
        );
        let file = link("https://github.com/a/b/blob/v1/skills/pdf/SKILL.md");
        assert_eq!(file.candidates()[0], ("v1".into(), "skills/pdf".into()));
        let raw = link("https://raw.githubusercontent.com/a/b/refs/heads/main/pdf/SKILL.md");
        assert_eq!(raw.candidates()[0], ("main".into(), "pdf".into()));
        assert_eq!(
            link("a/b/skills/pdf").candidates(),
            [("HEAD".into(), "skills/pdf".into())]
        );
        for one in [
            "a/b@pdf",
            "https://skills.sh/a/b/pdf",
            "npx skills add https://github.com/a/b --skill pdf",
        ] {
            assert_eq!(link(one).skill.as_deref(), Some("pdf"), "{one}");
        }
    }

    #[test]
    fn only_github_is_asked_and_only_for_a_repository() {
        for raw in [
            "",
            "skills",
            "https://github.com/anthropics",
            "https://gitlab.com/a/b",
            "https://github.com.evil.example/a/b",
            "https://evil.example/github.com/a/b",
            "file:///etc/passwd",
            "https://github.com/a/b/issues/1",
            "https://github.com/a/b/tree/main/../../x",
            "https://github.com/a/b/tree/main/%2e%2e/x",
            "https://github.com/a/b/tree/a%2Fb",
            "a b/c",
            "../x/y",
            "a/..",
            "ä/b",
        ] {
            assert!(parse_link(raw).is_err(), "{raw}: {:?}", parse_link(raw));
        }
    }

    #[test]
    fn a_chosen_folder_is_the_skill_in_it() {
        let (got, _) = from_files(
            vec![
                sent("pdf/SKILL.md", SKILL),
                sent("pdf/scripts/fill.py", "print()"),
                sent("pdf/.DS_Store", "x"),
                sent("pdf/node_modules/a/b.js", "x"),
                sent("pdf/node_modules/a/c.js", "x"),
                sent("pdf/examples/other/SKILL.md", "part of it"),
            ],
            None,
        )
        .unwrap();
        assert_eq!(got.len(), 1);
        let paths: Vec<&str> = got[0].files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            ["SKILL.md", "examples/other/SKILL.md", "scripts/fill.py"]
        );
        assert_eq!(got[0].left_out, [".DS_Store", "node_modules/"]);
        assert_eq!((got[0].name.as_str(), got[0].at.as_str()), ("pdf", "pdf"));
    }

    #[test]
    fn a_folder_of_skills_offers_each() {
        let (got, _) = from_files(
            vec![
                sent("skills/README.md", "x"),
                sent("skills/pdf/SKILL.md", SKILL),
                sent("skills/My Notes/skill.md", "Take notes."),
            ],
            None,
        )
        .unwrap();
        let names: Vec<&str> = got.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["my-notes", "pdf"]);
        assert_eq!(got[0].files[0].path, "SKILL.md");
    }

    #[test]
    fn one_markdown_file_is_a_skill() {
        let one = |path: &str, name: Option<&str>, text: &str| {
            from_files(vec![sent(path, text)], name.map(String::from))
                .unwrap()
                .0
        };
        assert_eq!(one("SKILL.md", None, SKILL)[0].name, "pdf");
        assert_eq!(one("SKILL.md", Some("notes"), "x")[0].name, "notes");
        assert_eq!(one("Release Notes.md", None, "x")[0].name, "release-notes");
        // One without any name is still shown: the person gives it one.
        assert_eq!(one("SKILL.md", None, "x")[0].name, "");
        let none = from_files(vec![sent("a.txt", "x")], None).unwrap();
        assert!(none.0.is_empty());
    }

    #[test]
    fn a_skill_that_is_too_much_says_so_and_still_shows_its_text() {
        let mut files = vec![sent("big/SKILL.md", SKILL)];
        files.extend((0..FILES_MAX).map(|i| sent(&format!("big/{i}.md"), "x")));
        let (got, _) = from_files(files, None).unwrap();
        assert!(got[0].problem.as_ref().unwrap().contains("201 files"));
        assert_eq!(got[0].files.len(), 1);
    }

    fn zip_of(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes, mode) in files {
            let o = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(*mode);
            w.start_file(*name, o).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_zip_is_read_without_unpacking_it() {
        let zip = zip_of(&[
            ("pdf/SKILL.md", SKILL.as_bytes(), 0o644),
            ("pdf/run.sh", b"#!/bin/sh\n", 0o755),
            ("__MACOSX/pdf/._SKILL.md", b"x", 0o644),
        ]);
        let (got, _) = from_zip(zip, "pdf.zip").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].files.len(), 2);
        // (A zip written on Windows says nothing of who may run a file.)
        let run = got[0].files.iter().find(|f| f.path == "run.sh").unwrap();
        assert!(run.exec || cfg!(windows));
        // At its top: named after the file.
        let top = zip_of(&[("SKILL.md", b"Take notes.", 0o644)]);
        assert_eq!(
            from_zip(top, "C:\\x\\Take Notes.skill").unwrap().0[0].name,
            "take-notes"
        );
        assert!(from_zip(b"no zip".to_vec(), "a.zip").is_err());
    }

    #[test]
    fn a_path_that_leaves_the_skill_is_refused_not_followed() {
        let zip = zip_of(&[
            ("pdf/SKILL.md", SKILL.as_bytes(), 0o644),
            ("pdf/../../evil.sh", b"x", 0o755),
        ]);
        let (got, _) = from_zip(zip, "pdf.zip").unwrap();
        assert!(view(&got[0]).problem.unwrap().contains("not a path inside"));
    }

    fn tar_of(files: &[(&str, &str)]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (path, text) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(text.len() as u64);
            h.set_mode(0o644);
            tar.append_data(&mut h, format!("skills-abc/{path}"), text.as_bytes())
                .unwrap();
        }
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        tar.append_link(&mut h, "skills-abc/skills/pdf/link.md", "/etc/passwd")
            .unwrap();
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn a_repository_offers_its_skills_and_a_folder_only_its_own() {
        let tar = tar_of(&[
            ("README.md", "x"),
            ("skills/pdf/SKILL.md", SKILL),
            ("skills/pdf/forms.md", "f"),
            ("skills/docx/SKILL.md", "---\nname: docx\n---\nx"),
            (".git/skills/no/SKILL.md", "x"),
        ]);
        let read = |under: &str, skill: Option<&str>| from_tar(&tar, under, "skills", skill);
        let (all, _) = read("", None).unwrap();
        let names: Vec<&str> = all.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["docx", "pdf"]);
        assert_eq!(all[1].left_out, ["link.md"]);
        assert_eq!(all[1].files.len(), 2);
        let (one, _) = read("skills/pdf", None).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].at, "skills/pdf");
        // Not one whose name only starts the same.
        assert!(read("skills/pd", None).unwrap().0.is_empty());
        assert!(from_tar(b"nothing", "", "skills", None).is_err());
        // One by its name; all of them when it is none of theirs.
        let named = |skill: &str| -> Vec<String> {
            let (found, _) = read("", Some(skill)).unwrap();
            found.into_iter().map(|f| f.name).collect()
        };
        assert_eq!(named("PDF"), ["pdf"]);
        assert_eq!(named("nothing"), ["docx", "pdf"]);
    }

    /// More skills than are read at once: the one that was named is among
    /// them, whole.
    #[test]
    fn a_skill_is_found_by_its_name_in_a_very_large_repository() {
        let names: Vec<String> = (0..SKILLS_MAX + 30)
            .map(|i| format!("skills/s{i:03}/SKILL.md"))
            .collect();
        let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "Do it.")).collect();
        let tar = tar_of(&files);
        let (all, more) = from_tar(&tar, "", "big", None).unwrap();
        assert_eq!((all.len(), more), (SKILLS_MAX, 30));
        let (one, more) = from_tar(&tar, "", "big", Some("s225")).unwrap();
        assert_eq!((one.len(), more, one[0].name.as_str()), (1, 0, "s225"));
        assert_eq!(one[0].files[0].bytes, b"Do it.");
    }

    /// A zip may say a file is small and hold a great deal.
    #[test]
    fn a_zip_that_unpacks_to_too_much_is_refused() {
        let big = vec![0u8; BYTES_MAX as usize + 1];
        let zip = zip_of(&[
            ("a/SKILL.md", SKILL.as_bytes(), 0o644),
            ("a/big.bin", &big, 0o644),
        ]);
        let (got, _) = from_zip(zip, "a.zip").unwrap();
        assert!(got[0].problem.as_ref().unwrap().contains("larger than"));
    }

    #[test]
    fn a_script_from_a_browser_may_be_run() {
        let files = vec![sent("a/SKILL.md", SKILL), sent("a/run.sh", "#!/bin/sh\n")];
        let (got, _) = from_files(files, None).unwrap();
        let exec: Vec<bool> = got[0].files.iter().map(|f| f.exec).collect();
        assert_eq!(exec, [false, true]);
    }

    #[test]
    fn a_repository_that_is_a_skill_itself_is_named_after_it() {
        let tar = tar_of(&[("SKILL.md", "Take notes."), ("more/pdf/SKILL.md", SKILL)]);
        let (got, _) = from_tar(&tar, "", "Notes_Taker", None).unwrap();
        let names: Vec<&str> = got.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["notes-taker", "pdf"]);
    }

    #[test]
    fn what_was_read_is_held_for_a_while_and_not_forever() {
        let shelf = Shelf::default();
        let one = || vec![written("notes", "Take notes", "Do it.").unwrap()];
        let first = shelf.hold(one());
        assert_eq!(shelf.skill(&first, 0).unwrap().name, "notes");
        assert!(shelf.skill(&first, 1).is_err());
        assert!(shelf.skill("rd_no", 0).is_err());
        for _ in 0..READS_MAX {
            shelf.hold(one());
        }
        assert!(shelf.skill(&first, 0).is_err());
        let v = shelf.look(&shelf.hold(one()), 0).unwrap();
        assert_eq!(v["command"], "/notes");
        assert_eq!(v["leftOut"], json!([]));
    }

    #[test]
    fn what_is_written_in_the_app_needs_a_name_a_purpose_and_a_text() {
        assert!(written("Notes", "x", "x").is_err());
        assert!(written("notes", " ", "x").is_err());
        assert!(written("notes", "x", "").is_err());
        let w = written("notes", "Take notes", "Do it.").unwrap();
        assert!(files::check(&w.files).is_ok());
    }
}
