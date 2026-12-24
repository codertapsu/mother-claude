//! The code that travels for a role this computer runs: the lead's coming
//! in ([`begin`], [`put_chunk`], [`take_code`]) and what the role did going
//! back ([`collect`], [`result_info`], [`result_bytes`]). A role that works
//! in place has none of it ([`super::place`]).

use super::*;

/// At most this many files in the lead's code.
const MAX_FILES: usize = 10_000;

/// The largest file it may hold.
const MAX_FILE: u64 = 1 << 40;

/// The incoming files' list, in the role's `.in` folder.
const MANIFEST: &str = "manifest.json";

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether the worktree holds nothing the lead has not got back: as its
/// last result left it, or as the code it got ([`as_left`]) — or it was set
/// for a review by a role that changes no files, which makes no work.
pub(super) async fn unchanged(state: &AppState, r: &HostedRecord) -> bool {
    let reads = r.spec.as_ref().is_some_and(|s| s.read_only);
    (r.for_review && reads) || as_left(state, r).await
}

/// Whether the worktree is, file by file, as its last result left it, or as
/// the code it got.
async fn as_left(state: &AppState, r: &HostedRecord) -> bool {
    let (Some(base), Some(base_tree)) = (r.base.clone(), r.base_tree.clone()) else {
        return true;
    };
    let folder = PathBuf::from(&r.folder);
    if !folder.join(".git").is_file() {
        return true;
    }
    let (git, last) = (state.machines.moves.git(), r.last.clone());
    tokio::task::spawn_blocking(move || {
        code::task_unchanged(&git, &folder, &base, &base_tree, last.as_ref())
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(false)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginBody {
    pub binding: String,
    /// The binding's secret, when the lead mints it (kept here; the lead
    /// keeps its hash). A binding this computer knows needs none.
    #[serde(default)]
    pub secret: Option<String>,
    pub team: String,
    #[serde(default)]
    pub team_label: String,
    pub role: String,
    #[serde(default)]
    pub role_title: String,
    pub project: String,
    #[serde(default)]
    pub project_name: String,
    /// Commits the lead has (results leave them out).
    #[serde(default)]
    pub haves: Vec<String>,
    /// It is for the role's next task, whose session may run: it is set up
    /// between two turns ([`code`]).
    #[serde(default)]
    pub next: bool,
    #[serde(default)]
    pub files: Vec<FileSpec>,
    /// It works in place (no files come): where, and under which account
    /// its folder is checked.
    #[serde(default)]
    pub in_place: Option<InPlace>,
    #[serde(default)]
    pub account: AccountAsk,
}

fn check_files(files: &[FileSpec], dir: &Path) -> ApiResult<()> {
    if files.len() > MAX_FILES {
        return Err(bad("Too many files."));
    }
    let mut seen = std::collections::HashSet::new();
    for f in files {
        if moves::file_path(dir, &f.name).is_none()
            || f.name == crate::claude::backup::session_pack::FILE
            || f.name == moves::ignored::FILE
            || !seen.insert(f.name.as_str())
        {
            return Err(bad("A file this computer does not take."));
        }
        if f.size > MAX_FILE || !is_sha256(&f.sha256) {
            return Err(bad("A file's size or hash."));
        }
    }
    if !files.iter().any(|f| f.name == code::META) {
        return Err(bad("The code has no record."));
    }
    Ok(())
}

fn check_begin(b: &BeginBody) -> ApiResult<()> {
    check_ids(&b.binding, &b.team, &b.role)?;
    if b.secret.as_deref().is_some_and(|s| !is_sha256(s)) {
        return Err(bad("The binding's secret."));
    }
    if b.project.is_empty()
        || b.project.len() > 4096
        || !crate::claude::paths::is_absolute_anywhere(&b.project)
        || b.project_name.len() > 300
        || b.team_label.len() > 200
        || b.role_title.len() > 200
    {
        return Err(bad("The project or the team."));
    }
    if b.haves.len() > code::MAX_HAVES || b.haves.iter().any(|h| !code::is_oid(h)) {
        return Err(bad("The commits the lead has."));
    }
    Ok(())
}

fn have_of(dir: &Path, name: &str) -> u64 {
    moves::file_path(dir, name).map_or(0, |p| chunks::have(&p))
}

/// A role's record as it is first made here, for the lead's computer
/// `from`.
#[allow(clippy::too_many_arguments)]
pub(super) fn new_record(
    state: &AppState,
    from: &str,
    b: &BeginBody,
    secret: String,
    checkout: String,
    folder: String,
    in_place: Option<InPlace>,
    via_lan: bool,
) -> HostedRecord {
    let now = m::now();
    HostedRecord {
        binding: b.binding.clone(),
        lead: from.to_string(),
        lead_name: m::peer_name(state, from),
        team: b.team.clone(),
        team_label: clean_label(&b.team_label, 64),
        role: b.role.clone(),
        role_title: clean_label(&b.role_title, 60),
        project: b.project.clone(),
        project_name: if b.project_name.is_empty() {
            crate::machines::setup::folders::name_of(&b.project)
        } else {
            clean_label(&b.project_name, 200)
        },
        checkout,
        folder,
        // In place nothing comes: its session starts next.
        state: match in_place {
            Some(_) => HostState::Starting,
            None => HostState::Sending,
        },
        in_place,
        session: None,
        previous: Vec::new(),
        error: None,
        permission_mode: String::new(),
        model: None,
        effort: None,
        assistant: None,
        account_name: None,
        paths: Vec::new(),
        owns: Vec::new(),
        read_only: false,
        dangerous: false,
        asks_ungated: false,
        denials: 0,
        results: 0,
        result_task: None,
        landed: 0,
        kept_note: None,
        created_at: now,
        started_at: None,
        stopped_at: None,
        heard_at: now,
        via_lan: Some(via_lan),
        updated_at: now,
        secret,
        account: None,
        base: None,
        base_tree: None,
        half_set: false,
        set_for: None,
        for_review: false,
        haves: b.haves.clone(),
        last: None,
        result_tip: None,
        result_files: Vec::new(),
        result_base: None,
        spec: None,
    }
}

/// `POST /peer/teams/roles`: the lead's code is coming for a role (made
/// here the first time, with its binding). Answers what arrived of each
/// file. A role that works in place: [`begin_in_place`].
pub async fn begin(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: BeginBody,
) -> ApiResult<Value> {
    check_begin(&b)?;
    if let Some(p) = &b.in_place {
        return begin_in_place(state, ctx, from, &b, p).await;
    }
    let roles = &state.machines.work.roles;
    let dir = roles
        .dir_of(&b.binding)
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let in_dir = dir.join(IN_DIR);
    check_files(&b.files, &in_dir)?;
    let known = roles.get(&b.binding);
    let checkout = checkout_for(state, from, &b.project, known.as_deref()).await?;
    let via_lan = matches!(ctx.principal, Principal::Peer { lan: true, .. });
    match roles.get(&b.binding) {
        Some(h) => {
            let r = h.record();
            if r.lead != from
                || r.team != b.team
                || r.role != b.role
                || r.in_place.is_some()
                || b.secret
                    .as_deref()
                    .is_some_and(|s| !super::super::same_text(&r.secret, s))
            {
                return Err(mismatch());
            }
            if liveness(state, &r).0 {
                if !b.next {
                    return Err(ApiError::conflict(
                        "role_running",
                        "The role's session runs here: no new code while it works.",
                    ));
                }
                free(state, &r).await?;
            }
            h.update(|r| {
                r.haves = b.haves.clone();
                r.checkout = checkout.display().to_string();
                r.via_lan = Some(via_lan);
            });
            roles.save(&h);
        }
        None => {
            let Some(secret) = b.secret.clone() else {
                return Err(bad("A new role binding comes with its secret."));
            };
            let folder = dir.join(tree_name(&b.project_name, &b.project));
            let record = new_record(
                state,
                from,
                &b,
                secret,
                checkout.display().to_string(),
                folder.display().to_string(),
                None,
                via_lan,
            );
            let h = roles
                .insert(record)
                .ok_or_else(|| ApiError::conflict("role_exists", "That role is known here."))?;
            roles.save(&h);
            audit(state, "machine.role.asked", &h.record());
            publish(state);
        }
    }
    let _ = std::fs::remove_dir_all(&in_dir);
    std::fs::create_dir_all(&in_dir).map_err(|e| ApiError::internal(e.to_string()))?;
    crate::claude::transfer::private_dir(&dir);
    crate::claude::transfer::private_dir(&in_dir);
    crate::persist::write_json_private(&in_dir.join(MANIFEST), &b.files)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let files: Vec<Value> = b
        .files
        .iter()
        .map(|f| json!({ "name": f.name, "have": have_of(&in_dir, &f.name).min(f.size) }))
        .collect();
    Ok(json!({ "files": files }))
}

/// `PUT /peer/teams/roles/{binding}/files/{name}?offset=N`: the next chunk.
pub async fn put_chunk(
    state: &AppState,
    from: &str,
    binding: &str,
    name: &str,
    offset: u64,
    bytes: axum::body::Bytes,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let in_dir = state
        .machines
        .work
        .roles
        .dir_of(&h.binding)
        .map(|d| d.join(IN_DIR))
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let manifest: Option<Vec<FileSpec>> = crate::persist::read_json(&in_dir.join(MANIFEST));
    let f = manifest
        .and_then(|l| l.into_iter().find(|f| f.name == name))
        .ok_or_else(|| ApiError::not_found("not_found", "No such file in this code."))?;
    let path = moves::file_path(&in_dir, name)
        .ok_or_else(|| ApiError::unprocessable("role_bad_request", "No such file."))?;
    let _one = state.machines.work.roles.chunks.lock().await;
    let written =
        tokio::task::spawn_blocking(move || chunks::append(&path, offset, &bytes, f.size))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| match e {
                AppendError::Refused(Refusal::Offset(size)) => ApiError::conflict(
                    "offset_mismatch",
                    "This computer has another part of the file.",
                )
                .with("size", size),
                AppendError::Refused(Refusal::TooLong) => ApiError::unprocessable(
                    "role_bad_request",
                    "The file is longer than the lead said.",
                ),
                AppendError::Refused(Refusal::TooLarge) => {
                    ApiError::unprocessable("role_bad_request", "A chunk is at most 8 MiB.")
                }
                AppendError::Io(e) => {
                    ApiError::internal(format!("The file could not be written here: {e}"))
                }
            })?;
    Ok(json!({ "name": name, "size": written }))
}

/// `folder` set to `snap`. `again`: the last try did not finish, and what it
/// left can stand in the way of every other one (a lock in git's folder,
/// half a checkout) — then the worktree goes and is made anew.
fn set_worktree(
    git: &code::GitRunner,
    checkout: &Path,
    folder: &Path,
    snap: &str,
    again: bool,
) -> Result<(), code::CodeError> {
    match code::reset_work_tree(git, checkout, folder, snap) {
        Err(e) if again => {
            tracing::warn!(folder = %folder.display(), error = %e, "a role's half-set worktree is made again");
            code::remove_work_tree(git, checkout, folder)?;
            code::reset_work_tree(git, checkout, folder, snap)
        }
        done => done,
    }
    .map(|_| ())
}

/// Whether a role's worktree may move to the lead's newer code: it holds
/// nothing but the `results` made of it (`returned`), and none of them is
/// lost that way. A lead that keeps each as a branch of its own task has
/// them once it took them (`taken`); one that keeps a single branch for the
/// role must have merged the last (`merged`), or the next result would take
/// that work off the branch again.
fn may_move(returned: bool, results: u32, taken: Option<u32>, merged: bool) -> bool {
    returned && (merged || taken.is_some_and(|n| n >= results))
}

/// The code that came in, fetched into this computer's checkout and the
/// role's worktree set to it — made the first time, and again when setting
/// it did not finish; later moved to the lead's newer code only when that
/// loses nothing ([`may_move`]; `taken`: [`super::StartBody::taken`]) and
/// the role does not go on with a task it holds (else it keeps its own
/// work, and says so).
pub(super) async fn take_code(
    state: &AppState,
    h: &Arc<Hosted>,
    held: bool,
    taken: Option<u32>,
) -> ApiResult<()> {
    let r = h.record();
    // Never in a folder that is not a worktree of ours: this resets it.
    if r.in_place.is_some() {
        return Err(mismatch());
    }
    let in_dir = state
        .machines
        .work
        .roles
        .dir_of(&h.binding)
        .map(|d| d.join(IN_DIR))
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let files: Vec<FileSpec> =
        crate::persist::read_json(&in_dir.join(MANIFEST)).ok_or_else(|| {
            ApiError::conflict(
                "role_incomplete",
                "The lead's code did not come here: send it again.",
            )
        })?;
    let d = in_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        for f in &files {
            let path = moves::file_path(&d, &f.name).ok_or("a file has no place")?;
            chunks::finish(&path, f.size, &f.sha256)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .map_err(|why| {
        ApiError::conflict(
            "role_incomplete",
            format!("The lead's code did not arrive whole: {why}."),
        )
    })?;
    let fresh = r.needs_code();
    // Nothing in it the lead has not got back (as its last result left it,
    // or as the code it got)…
    let returned = !fresh && !held && unchanged(state, &r).await;
    let git = state.machines.moves.git();
    let (checkout, code_dir, folder, last_tip) = (
        PathBuf::from(&r.checkout),
        in_dir.join("code"),
        PathBuf::from(&r.folder),
        r.last.as_ref().map(|l| l.tip.clone()),
    );
    let (st, role) = (state.clone(), h.clone());
    let made = tokio::task::spawn_blocking(move || {
        let f = code::fetch_snapshot(&git, &checkout, &code_dir, &role.binding)?;
        // …and the lead's newer code holds what came back (it merged it),
        // or the lead keeps it apart.
        let merged = match &last_tip {
            Some(tip) => code::contains(&git, &checkout, tip, &f.meta.snap)?,
            None => true,
        };
        let moved = fresh || may_move(returned, r.results, taken, merged);
        let at = code::commit_of(&git, &checkout, &f.meta)?;
        if moved {
            // Kept before the first file changes: whatever stops it from
            // here on, the next start sets the worktree again.
            let again = role.update(|r| std::mem::replace(&mut r.half_set, true));
            st.machines.work.roles.save(&role);
            set_worktree(&git, &checkout, &folder, &at, again)?;
            // The snapshots before this one hold nothing anybody reads.
            let _ = code::prune_snapshots(&git, &checkout, &role.binding, 2);
        }
        Ok::<_, code::CodeError>((at, f.meta.wt_tree, moved))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let _ = std::fs::remove_dir_all(&in_dir);
    let (at, tree, moved) = match made {
        Ok(x) => x,
        Err(e) => {
            let why = format!("The lead's code could not be set up here: {e}");
            h.update(|r| {
                r.state = HostState::Error;
                r.error = Some(why.clone());
            });
            state.machines.work.roles.save(h);
            publish(state);
            return Err(ApiError::unprocessable("role_failed", why));
        }
    };
    h.update(|r| {
        if moved {
            r.half_set = false;
            r.base = Some(at.clone());
            r.base_tree = Some(tree.clone());
            r.last = match taken {
                // The next result is a task's of its own: it descends from
                // this code alone, never from another task's work.
                Some(_) => None,
                // The role's one branch only moves forward: the next result
                // still descends from the last one, and counts as unchanged
                // until the role changes something in the newer code.
                None => r.last.take().map(|l| TaskTip {
                    head: Some(at.clone()),
                    wt_tree: tree.clone(),
                    snap: l.snap,
                    tip: l.tip,
                }),
            };
            r.kept_note = None;
        } else {
            let note = if held {
                "It goes on with the task it holds, in its worktree as it left it."
            } else if !returned {
                "Its worktree holds work it has not given back with a task: it kept it rather \
                 than take the lead's newer code."
            } else if taken.is_some() {
                "Its last result has not reached the lead's computer yet: it kept its worktree \
                 rather than take the lead's newer code (its next start takes it)."
            } else {
                "Its worktree holds work the lead has not merged yet: it kept it rather than take \
                 the lead's newer code (once the lead merges the role's branch, its next start \
                 takes it)."
            };
            r.kept_note = Some(note.into());
        }
    });
    state.machines.work.roles.save(h);
    Ok(())
}

/// Whether the role's session here may have its files changed under it now:
/// it sits between turns with nothing of it running and nothing asked
/// (`409 role_busy`: the lead tries again).
async fn free(state: &AppState, r: &HostedRecord) -> ApiResult<()> {
    let live = r.assistant.is_some() || state.machines.work.tasks.sessions_live();
    let quiet = match r.session.as_deref().filter(|_| live) {
        Some(s) => crate::orchestration::runner::quiet(state, s).await,
        None => true,
    };
    match quiet {
        true => Ok(()),
        false => Err(at_work()),
    }
}

/// Work the role did for a task it no longer holds (it was cancelled, or
/// went to another role half way), given back as that task's result before
/// its worktree leaves it: nothing of it is lost, and the lead has it on
/// that task's branch — on the role's own when it did it after a review. How
/// many results there are now.
pub(super) async fn give_back(state: &AppState, h: &Arc<Hosted>) -> ApiResult<u32> {
    let r = h.record();
    // (In place its folder is its computer's, and nothing is taken.)
    if r.in_place.is_some() || r.needs_code() {
        return Ok(r.results);
    }
    // A merge nobody finished or a rebase would hold up every later task.
    let (git, folder) = (state.machines.moves.git(), PathBuf::from(&r.folder));
    let ended = tokio::task::spawn_blocking(move || code::end_half_done(&git, &folder)).await;
    match ended {
        Ok(Ok(Some(what))) => {
            tracing::info!(binding = %r.binding, what, "a role's half-done step is ended, its files as they are")
        }
        Ok(Ok(None)) => {}
        Ok(Err(e)) => {
            tracing::warn!(binding = %r.binding, error = %e, "what a role left half done could not be ended")
        }
        Err(e) => tracing::warn!(error = %e, "ending what a role left half done failed"),
    }
    if !unchanged(state, &r).await {
        let task = r.set_for.filter(|_| !r.for_review);
        collect_now(state, h, task).await.map_err(|e| {
            ApiError::unprocessable(
                "role_failed",
                format!("What the role had left in its worktree could not be kept: {e}"),
            )
        })?;
    }
    Ok(h.peek(|r| r.results))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeBody {
    /// The task it is for, and whether that is a review.
    #[serde(default)]
    pub task: Option<u64>,
    #[serde(default)]
    pub review: bool,
    /// The commit the task starts from.
    pub at: String,
    /// The results the lead took, each a branch of its own task there.
    pub taken: u32,
    /// The code arrived (`POST /peer/teams/roles` with `next`, and its
    /// files): set the worktree to it. Else only what it takes is asked.
    #[serde(default)]
    pub arrived: bool,
}

/// `POST /peer/teams/roles/{binding}/code`: the code of the role's next
/// task, while its session runs — between two turns, with nothing of it
/// running (`409 role_busy`). First asked what it takes: work the role did
/// for a task it lost is made a result (`results`: the lead takes those
/// before anything moves), and whether the worktree is at that commit
/// already (`set`), else what a transfer may leave out (`haves`). Then,
/// once it `arrived`, the worktree is set to it, the session closed to
/// messages meanwhile.
pub async fn code(state: &AppState, from: &str, binding: &str, b: CodeBody) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    if !code::is_oid(&b.at) {
        return Err(bad("The commit."));
    }
    let _one = h.work.lock().await;
    let r = h.record();
    // Never in a folder that is not a worktree of ours: this resets it.
    if r.in_place.is_some() {
        return Err(mismatch());
    }
    let (alive, was) = (liveness(state, &r).0, r.state);
    if alive {
        free(state, &r).await?;
    }
    let results = give_back(state, &h).await?;
    let r = h.record();
    let there = !r.needs_code()
        && r.last.is_none()
        && r.base.as_deref() == Some(b.at.as_str())
        && as_left(state, &r).await;
    if !there && b.arrived {
        if b.taken < results {
            return Err(ApiError::conflict(
                "work_first",
                "The role's last work here has not reached the lead's computer yet.",
            ));
        }
        let held = match &r.session {
            Some(s) if alive && r.assistant.is_some() => Some(Still::Conversation(
                crate::chatgpt::threads::hold(state, s)
                    .await
                    .map_err(|_| at_work())?,
            )),
            Some(s) if alive && state.machines.work.tasks.sessions_live() => {
                Some(Still::Session(s, still(state, s)?))
            }
            _ => None,
        };
        let set = take_code(state, &h, false, Some(b.taken)).await;
        match held {
            Some(Still::Session(session, held)) => {
                state.control.reopen(session);
                drop(held);
            }
            // What was written to it meanwhile goes in now.
            Some(Still::Conversation(held)) => drop(held),
            None => {}
        }
        // Its session runs on either way; what failed is said beside it.
        h.update(|r| {
            if alive {
                r.state = was;
            }
            if set.is_ok() {
                r.error = None;
            }
        });
        state.machines.work.roles.save(&h);
        set?;
    }
    if there || b.arrived {
        h.update(|r| {
            r.set_for = b.task;
            r.for_review = b.review;
        });
        state.machines.work.roles.save(&h);
        publish(state);
        let base = h.peek(|r| r.base.clone());
        return Ok(json!({ "set": true, "base": base, "results": results }));
    }
    let git = state.machines.moves.git();
    let (checkout, w) = (PathBuf::from(&r.checkout), h.binding.clone());
    let haves = tokio::task::spawn_blocking(move || code::haves(&git, &checkout, Some(&w)))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::unprocessable("role_failed", e.to_string()))?;
    Ok(json!({ "set": false, "results": results, "haves": haves.haves }))
}

/// A role's session kept between two turns while its files change.
enum Still<'a> {
    /// Closed to messages, and opened again.
    Session(&'a str, crate::claude::switch::Restarting),
    /// Messages wait meanwhile (`chatgpt::threads::hold`).
    Conversation(tokio::sync::OwnedMutexGuard<()>),
}

fn at_work() -> ApiError {
    ApiError::conflict(
        "role_busy",
        "The role's session works here: its next task's code waits until its turn ends.",
    )
}

/// The role's session closed to messages while its files change, as one
/// that restarts is (`switch::Restarting`): a turn that began half way would
/// read two codes at once.
fn still(state: &AppState, session: &str) -> ApiResult<crate::claude::switch::Restarting> {
    use crate::claude::switch::{close_for_restart, Restart};
    const FOR: Restart = Restart {
        needs: "Its next task's code needs",
        again: "it is set up",
        withdrawn: "its next task's code is set up",
    };
    close_for_restart(state, session, &FOR)
        .map(|(_, held)| held)
        .map_err(|_| at_work())
}

/// What the role's session did since the last result, taken for task `task`
/// (a snapshot of its worktree, its bundle ready for the lead): the newest
/// result the lead has not taken yet — this one, or an earlier one when
/// nothing changed since — or `None`.
pub(crate) async fn collect(
    state: &AppState,
    h: &Arc<Hosted>,
    task: Option<u64>,
) -> Result<Option<u32>, String> {
    let _one = h.work.lock().await;
    collect_now(state, h, task).await
}

/// [`collect`], by who holds the role's work already.
async fn collect_now(
    state: &AppState,
    h: &Arc<Hosted>,
    task: Option<u64>,
) -> Result<Option<u32>, String> {
    let r = h.record();
    // In place nothing is taken: its work stays in its folder. What is half
    // set holds nothing of the role's.
    if r.in_place.is_some() || r.half_set {
        return Ok((r.results > r.landed).then_some(r.results));
    }
    let (Some(base), Some(base_tree), Some(dir)) = (
        r.base.clone(),
        r.base_tree.clone(),
        state.machines.work.roles.dir_of(&h.binding),
    ) else {
        return Ok(None);
    };
    let seq = r.results + 1;
    let results = dir.join(RESULTS_DIR);
    let res_dir = results.join(seq.to_string());
    let _ = std::fs::remove_dir_all(&res_dir);
    // The lead has the last result once it took it.
    let mut haves = r.haves.clone();
    if r.landed >= r.results {
        if let Some(l) = &r.last {
            haves.insert(0, l.snap.clone());
            haves.insert(0, l.tip.clone());
        }
    }
    let req = TaskResultRequest {
        task: h.binding.clone(),
        epoch: m::now().max(1) as u64,
        machine: m::this_name(state),
        out_dir: res_dir.join("code"),
        base: base.clone(),
        base_tree,
        last: r.last.clone(),
        haves,
    };
    let git = state.machines.moves.git();
    let folder = PathBuf::from(&r.folder);
    let rd = res_dir.clone();
    let taken = tokio::task::spawn_blocking(
        move || -> Result<Option<(TaskTip, Vec<FileSpec>)>, String> {
            std::fs::create_dir_all(&rd).map_err(|e| e.to_string())?;
            crate::claude::transfer::private_dir(&rd);
            match code::task_result(&git, &folder, &req).map_err(|e| e.to_string())? {
                TaskResult::Unchanged => {
                    let _ = std::fs::remove_dir_all(&rd);
                    Ok(None)
                }
                TaskResult::Made { meta, tip } => {
                    let files = crate::machines::work::source::files_of(&rd, &meta)?;
                    let files: Vec<FileSpec> = files
                        .into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect();
                    Ok(Some((tip, files)))
                }
            }
        },
    )
    .await
    .map_err(|e| e.to_string())??;
    let Some((tip, files)) = taken else {
        // Nothing new: the newest result, if the lead has not taken it.
        return Ok((r.results > r.landed).then_some(r.results));
    };
    h.update(|r| {
        r.results = seq;
        r.result_tip = Some(tip.clone());
        r.last = Some(tip);
        r.result_files = files;
        r.result_base = Some(base);
        r.result_task = task;
    });
    // Older results' files go: the lead takes the newest.
    if let Ok(entries) = std::fs::read_dir(&results) {
        for e in entries.flatten() {
            let older = e
                .file_name()
                .to_string_lossy()
                .parse::<u32>()
                .is_ok_and(|n| n < seq);
            if older {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    state.machines.work.roles.save(h);
    audit(state, "machine.role.result", &h.record());
    publish(state);
    Ok(Some(seq))
}

/// `GET /peer/teams/roles/{binding}/result`: the newest result's files, tip,
/// the code it was made on and the task it was made for.
pub async fn result_info(state: &AppState, from: &str, binding: &str) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    // (A record from before `result_tip` has it in `last`.)
    let Some(tip) = r.result_tip.or(r.last).filter(|_| r.results > 0) else {
        return Err(ApiError::not_found(
            "no_result",
            "The role has no result yet.",
        ));
    };
    Ok(json!({
        "seq": r.results,
        "files": r.result_files,
        "last": tip,
        "base": r.result_base,
        "task": r.result_task,
    }))
}

#[derive(Debug, Deserialize)]
pub struct BytesQuery {
    pub seq: u32,
    #[serde(default)]
    pub offset: Option<u64>,
}

/// `GET /peer/teams/roles/{binding}/result/files/{name}?seq=&offset=`: up to
/// 8 MiB of one of the newest result's files.
pub async fn result_bytes(
    state: &AppState,
    from: &str,
    binding: &str,
    name: &str,
    q: BytesQuery,
) -> ApiResult<Vec<u8>> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if q.seq != r.results {
        return Err(ApiError::conflict(
            "result_replaced",
            "A newer result replaced that one: take the newest.",
        ));
    }
    let f = r
        .result_files
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| ApiError::not_found("not_found", "No such file in the result."))?;
    let dir = state
        .machines
        .work
        .roles
        .dir_of(binding)
        .map(|d| d.join(RESULTS_DIR).join(q.seq.to_string()))
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let path = moves::file_path(&dir, name)
        .ok_or_else(|| ApiError::not_found("not_found", "No such file in the result."))?;
    let size = f.size;
    let offset = q.offset.unwrap_or(0).min(size);
    let n = ((size - offset) as usize).min(chunks::CHUNK);
    tokio::task::spawn_blocking(move || chunks::read_chunk(&path, offset, n))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::may_move;

    #[test]
    fn a_worktree_moves_to_newer_code_only_when_no_result_is_lost() {
        // A lead with a branch for each task: once it has every result,
        // merged or not.
        assert!(may_move(true, 2, Some(2), false));
        assert!(!may_move(true, 2, Some(1), false), "one is on its way");
        assert!(may_move(true, 0, Some(0), true), "nothing made yet");
        // A lead with one branch for the role: once it merged the last.
        assert!(!may_move(true, 2, None, false));
        assert!(may_move(true, 2, None, true));
        // Never over work nobody took.
        assert!(!may_move(false, 2, Some(2), true));
        assert!(!may_move(false, 0, None, true));
    }
}
