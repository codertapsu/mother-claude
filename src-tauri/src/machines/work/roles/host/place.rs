//! A role that works in place: in a folder of this computer the team names,
//! never a copy of the lead's code. Its folder's checks, what git reads of
//! its work there, and the files its tasks deliver.

use super::*;

/// A folder another computer names: a path's shape before anything looks
/// at it. A plain one, with no `.` or `..` part: whether Claude Code was
/// trusted in a folder and which team it is in are asked about the path as
/// it is written, and `/trusted/../other` is `/other` under another name.
pub(super) fn path_shaped(f: &str) -> bool {
    !f.trim().is_empty()
        && f.len() <= 4096
        && !f.chars().any(char::is_control)
        && !crate::claude::paths::has_dot_segments(f)
}

/// One of a team's folders here, as a session start by somebody who is not
/// at this desktop finds it: it exists and Claude Code was trusted in it,
/// in the config directory of the account the role runs under. Said in
/// words the lead's computer can show (they name the folder and this
/// computer).
fn folder_here(state: &AppState, account: &str, folder: &str) -> ApiResult<String> {
    let home = state
        .accounts
        .home(account)
        .unwrap_or_else(|| state.home.clone());
    let caller = Caller {
        may_dangerous: false,
        desktop: false,
    };
    let this = m::this_name(state);
    let shown = clean_label(folder, 300);
    owned::launch_cwd(&home, folder, caller).map_err(|e| match e.code.as_str() {
        "untrusted_cwd" => ApiError::forbidden(
            "untrusted_cwd",
            format!(
                "Claude Code has not been trusted in {shown} on {this} yet: open that folder \
                 once in Claude Code there, then start the role again."
            ),
        ),
        _ => ApiError::unprocessable(
            "invalid_cwd",
            format!("{shown} is not a folder on {this}: say where the team's folder is there."),
        ),
    })
}

/// The roles other computers' teams run in place in `folder` here (as it
/// is written, or as the two resolve): a folder is in one team at a time,
/// so neither a team started here nor another team's role takes it too.
pub fn in_place_in(state: &AppState, folder: &str) -> Vec<HostedRecord> {
    let same = |other: &str| {
        crate::claude::paths::same_path(other, folder)
            || crate::claude::paths::same_dir(Path::new(other), Path::new(folder))
    };
    state
        .machines
        .work
        .roles
        .all()
        .into_iter()
        .map(|h| h.record())
        .filter(|r| r.in_place.as_ref().is_some_and(|p| same(&p.folder)))
        .collect()
}

/// Where a role works in place, checked as at every start of a session
/// here: the folder (and the team's other folders its session may use)
/// exists and Claude Code was trusted in it; a role with a worktree of its
/// own needs a repository's top; no team here and no other team's role
/// works in it (a folder is in one team at a time). The place as this
/// computer writes it.
pub(super) fn check_place(
    state: &AppState,
    from: &str,
    team: &str,
    role: &str,
    account: &str,
    p: &InPlace,
) -> ApiResult<InPlace> {
    if !path_shaped(&p.folder)
        || p.add_folders.len() > templates::MAX_FOLDERS
        || !p.add_folders.iter().all(|f| path_shaped(f))
    {
        return Err(bad("The role's folder."));
    }
    let this = m::this_name(state);
    let folder = folder_here(state, account, &p.folder)?;
    if p.worktree && !Path::new(&folder).join(".git").exists() {
        return Err(ApiError::unprocessable(
            "not_a_git_repository",
            format!(
                "The {role} role works in a git worktree of its own, and {folder} on {this} is \
                 not a git repository (its top folder)."
            ),
        ));
    }
    let taken = |by: String, hint: &str| {
        ApiError::conflict(
            "folder_in_team",
            format!(
                "{folder} on {this} is in {by} already: a folder is in one team at a time.{hint}"
            ),
        )
    };
    if let Some(t) = state.teams.using_folder(&folder) {
        return Err(taken(format!("the {} team there", t.label), ""));
    }
    // A role another computer's team runs here. Its team may be gone (it
    // was removed while this computer could not be told, and has not been
    // asked again yet): what frees the folder then is said with it.
    let gone = format!(
        " If that team is gone, remove its role on {this} under Computers › Activity › Team roles."
    );
    let others = in_place_in(state, &folder);
    if let Some(r) = others.iter().find(|r| r.lead != from || r.team != team) {
        let whose = match r.lead == from {
            true => format!("your {} team", r.team_label),
            false => format!(
                "the {} team of {}",
                r.team_label,
                m::peer_name(state, &r.lead)
            ),
        };
        return Err(taken(whose, &gone));
    }
    let mut add_folders = Vec::new();
    for f in &p.add_folders {
        let f = folder_here(state, account, f)?;
        if crate::claude::paths::same_path(&f, &folder) || add_folders.contains(&f) {
            continue;
        }
        add_folders.push(f);
    }
    Ok(InPlace {
        folder,
        worktree: p.worktree,
        add_folders,
    })
}

/// Whether a role's record is of the place a request names: the same
/// folder, with or without a worktree of its own.
pub(super) fn same_place(r: &HostedRecord, p: &InPlace) -> bool {
    r.in_place.as_ref().is_some_and(|have| {
        have.worktree == p.worktree && crate::claude::paths::same_path(&have.folder, &p.folder)
    })
}

/// The folder on the lead's computer that code sync keeps the same as
/// `folder` here (a pair both computers turned on, `folder` in it or it in
/// `folder`): what the role changes here travels there like anyone's edits.
fn synced_with(state: &AppState, from: &str, folder: &str) -> Option<String> {
    use crate::machines::sync::inside;
    state.machines.sync.read(|f| {
        f.pairs
            .iter()
            .find(|p| {
                p.machine == from
                    && p.active()
                    && (inside(folder, &p.folder) || inside(&p.folder, folder))
            })
            .map(|p| p.there.clone())
    })
}

/// [`prepare`] for a role that works in place: this computer's `control`
/// grant, the folder checked ([`check_place`]), then its own admission with
/// that folder as the project. No code is asked for.
pub(super) async fn prepare_in_place(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: &PrepareBody,
    p: &InPlace,
) -> ApiResult<Value> {
    check_control(state, ctx)?;
    let (account, account_name) = super::chatgpt::account(state, b.assistant, &b.account)?;
    let place = check_place(state, from, &b.team, &b.role, &account, p)?;
    let base = place.base(&b.role);
    let synced = synced_with(state, from, &place.folder);
    let known = state.machines.work.roles.get(&b.binding);
    if let Some(h) = &known {
        let r = h.record();
        if r.lead != from || r.team != b.team || r.role != b.role || !same_place(&r, &place) {
            return Err(mismatch());
        }
        if liveness(state, &r).0 {
            return Ok(json!({
                "admitted": true,
                "alive": true,
                "known": true,
                "inPlace": true,
                "session": r.session,
                "folder": r.folder,
                "checkout": r.checkout,
                "os": crate::machines::protocol::this_os(),
                "account": account_name,
                "synced": synced,
            }));
        }
    }
    let running = launcher::running_workers(state).await;
    let req = StartRequest {
        project: place.folder.clone(),
        role: b.role.clone(),
        model: b.model.clone(),
        priority: b.priority,
        account: Some(account),
        lead: false,
        team: Some(super::super::team_there(from, &b.team)),
        assistant: b.assistant,
    };
    if let Some(reasons) = super::room(state, known.as_ref(), &req, &running).await {
        return Ok(json!({
            "admitted": false,
            "reasons": reasons,
            "known": known.is_some(),
            "inPlace": true,
        }));
    }
    let record = known.as_ref().map(|h| h.record());
    let can_resume = match (&b.resume, &record) {
        (Some(id), Some(r)) => resumable(state, r, id, b.assistant).await,
        _ => false,
    };
    Ok(json!({
        "admitted": true,
        "alive": false,
        "known": record.is_some(),
        "resumable": can_resume,
        "wantsCode": false,
        "inPlace": true,
        "checkout": place.folder,
        "folder": base,
        "os": crate::machines::protocol::this_os(),
        "account": account_name,
        "synced": synced,
    }))
}

/// [`begin`] for a role that works in place: no code comes, so this only
/// makes the role here the first time, with its binding's secret — after
/// this computer's `control` grant and the folder's checks.
pub(super) async fn begin_in_place(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: &BeginBody,
    p: &InPlace,
) -> ApiResult<Value> {
    check_control(state, ctx)?;
    if !b.files.is_empty() {
        return Err(bad("A role that works in place takes no code."));
    }
    let (account, _) = task_account(state, &b.account)?;
    let place = check_place(state, from, &b.team, &b.role, &account, p)?;
    let roles = &state.machines.work.roles;
    let via_lan = matches!(ctx.principal, Principal::Peer { lan: true, .. });
    match roles.get(&b.binding) {
        Some(h) => {
            let r = h.record();
            if r.lead != from
                || r.team != b.team
                || r.role != b.role
                || !same_place(&r, &place)
                || b.secret
                    .as_deref()
                    .is_some_and(|s| !super::super::same_text(&r.secret, s))
            {
                return Err(mismatch());
            }
            h.update(|r| r.via_lan = Some(via_lan));
            roles.save(&h);
        }
        None => {
            let Some(secret) = b.secret.clone() else {
                return Err(bad("A new role binding comes with its secret."));
            };
            let record = new_record(
                state,
                from,
                b,
                secret,
                place.folder.clone(),
                place.base(&b.role),
                Some(place),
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
    Ok(json!({ "files": [], "inPlace": true }))
}

/// Where a role that works in place reads as it works here: its own
/// worktree once Claude Code made it (`true`), else the folder itself —
/// before the worktree is made, the commit Claude Code makes it from.
fn checkout_in_place(r: &HostedRecord) -> Option<(PathBuf, bool)> {
    let place = r.in_place.as_ref()?;
    let tree = place.base(&r.role);
    Some(if place.worktree && Path::new(&tree).is_dir() {
        (PathBuf::from(tree), true)
    } else {
        (PathBuf::from(&place.folder), false)
    })
}

/// The commit a role that works in place is at here now
/// ([`checkout_in_place`]): where the work of a task it is handed starts.
/// `None`: no commit, no repository, or git failed (logged).
pub(super) async fn head_in_place(state: &AppState, r: &HostedRecord) -> Option<String> {
    let (path, _) = checkout_in_place(r)?;
    let git = state.machines.moves.git();
    match tokio::task::spawn_blocking(move || code::head_of(&git, &path)).await {
        Ok(Ok(head)) => head,
        Ok(Err(code::CodeError::NotARepository(_))) => None,
        Ok(Err(e)) => {
            tracing::warn!(binding = %r.binding, error = %e, "where a role's work starts could not be read");
            None
        }
        Err(e) => {
            tracing::warn!(binding = %r.binding, error = %e, "where a role's work starts could not be read");
            None
        }
    }
}

/// What [`work_there`] read.
pub(super) struct ReadThere {
    /// What the lead's board is told.
    pub(super) work: WorkThere,
    /// The checkout as git read it; none when it is no repository.
    pub(super) state: Option<code::HeadState>,
    /// It is the role's own worktree.
    pub(super) own: bool,
}

/// Where a role that works in place stands in its folder, for the lead's
/// board at `task_done`: the branch and the commit git names there and the
/// tracked files left uncommitted, read as a role's checkout on the lead's
/// computer is (`code::head_state`: the repository's filters never run).
/// Read only; nothing is taken or sent.
pub(super) async fn work_there(state: &AppState, r: &HostedRecord) -> Option<ReadThere> {
    let (at, own) = checkout_in_place(r)?;
    let dir = at.to_string_lossy().into_owned();
    let git = state.machines.moves.git();
    let read = tokio::task::spawn_blocking(move || code::head_state(&git, &at)).await;
    match read {
        Ok(Ok(s)) => Some(ReadThere {
            work: WorkThere {
                folder: dir,
                branch: s.branch.clone(),
                head: s.head.clone(),
                changed: u32::try_from(s.dirty_count).unwrap_or(u32::MAX),
                no_git: false,
            },
            state: Some(s),
            own,
        }),
        Ok(Err(code::CodeError::NotARepository(_))) => Some(ReadThere {
            work: WorkThere {
                folder: dir,
                no_git: true,
                ..WorkThere::default()
            },
            state: None,
            own,
        }),
        Ok(Err(e)) => {
            tracing::warn!(binding = %r.binding, error = %e, "a role's folder could not be read");
            None
        }
        Err(e) => {
            tracing::warn!(binding = %r.binding, error = %e, "a role's folder could not be read");
            None
        }
    }
}

/// `POST /peer/teams/roles/{binding}/diff`: what the lead asks of a
/// task's work in the folder of a role that works in place here.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffBody {
    /// Where the task's work started: a commit this computer read as the
    /// task was handed out.
    pub base: String,
    /// Where it ended (read here at its `task_done`); none: where the
    /// role's checkout is now.
    #[serde(default)]
    pub head: Option<String>,
    /// Only these files' patches (at most `code::MAX_ASKED`).
    #[serde(default)]
    pub files: Vec<String>,
    /// The patches' byte budget (at most `code::MAX_BUDGET`).
    #[serde(default)]
    pub max: Option<usize>,
}

/// `POST /peer/teams/roles/{binding}/diff`: the diff of a task's work in
/// the folder of a role that works in place here, for its lead's board
/// (`task_diff`) — which keeps the two commits, both read here — or from
/// the first up to where the role's checkout is now (`now`). The lead's
/// computer needs this computer's `run` and `control` grants, as for the
/// role's start. Read as every diff Mother Claude reads
/// (`code::range_diff`): full object ids that this folder's repository
/// holds, relative paths matched literally, and no diff program, text
/// conversion or filter of the repository's ever run.
pub async fn diff(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: DiffBody,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    let Some(place) = r.in_place.clone() else {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role works at your computer's code: its work is on your computer.",
        ));
    };
    check_control(state, ctx)?;
    let asked_ok = code::is_oid(&b.base)
        && b.head.as_deref().is_none_or(code::is_oid)
        && b.files.len() <= code::MAX_ASKED
        && b.files.iter().all(|f| code::safe_rel_path(f))
        && b.max.is_none_or(|m| m <= code::MAX_BUDGET);
    if !asked_ok {
        return Err(ApiError::unprocessable(
            "invalid_diff",
            format!(
                "A diff is asked with two full commit ids, at most {} relative paths and a \
                 budget of at most {} bytes.",
                code::MAX_ASKED,
                code::MAX_BUDGET
            ),
        ));
    }
    let this = m::this_name(state);
    let (head, now) = match b.head.clone() {
        Some(head) => (head, false),
        None => match head_in_place(state, &r).await {
            Some(head) => (head, true),
            None => {
                return Err(ApiError::conflict(
                    "no_head",
                    format!(
                        "The role's checkout of {} on {this} has no commit to read now.",
                        place.folder
                    ),
                ))
            }
        },
    };
    let git = state.machines.moves.git();
    // The repository's own folder: its worktrees share its commits.
    let (repo, base, files, max, until) = (
        PathBuf::from(&place.folder),
        b.base.clone(),
        b.files.clone(),
        b.max,
        head.clone(),
    );
    let read = tokio::task::spawn_blocking(move || {
        code::range_diff(
            &git,
            &repo,
            &code::DiffRequest {
                base: &base,
                head: &until,
                files: &files,
                max,
                only: None,
            },
        )
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    match read {
        Ok(d) => Ok(json!({ "diff": d, "now": now })),
        Err(code::CodeError::NotARepository(_)) => Err(ApiError::unprocessable(
            "not_a_git_repository",
            format!("{} on {this} is not a git repository.", place.folder),
        )),
        Err(code::CodeError::Invalid {
            what: "commit (not in this repository)",
            value,
        }) => Err(ApiError::unprocessable(
            "commit_unknown",
            format!(
                "The commit {} is not in the repository of {} on {this}.",
                &value[..12.min(value.len())],
                place.folder
            ),
        )),
        Err(e @ code::CodeError::Invalid { .. }) => {
            Err(ApiError::unprocessable("invalid_diff", e.to_string()))
        }
        Err(e) => Err(ApiError::unprocessable("git_failed", e.to_string())),
    }
}

/// `POST /peer/teams/roles/{binding}/deliverables`: what the lead asks of
/// the files a task of a role that works in place here names to deliver.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverablesBody {
    /// The files, relative to the role's checkout here (at most
    /// `code::MAX_DELIVERABLES`).
    pub paths: Vec<String>,
    /// When the task was first handed out (milliseconds, the lead's
    /// clock): a file last written well before then reads as unchanged.
    #[serde(default)]
    pub since: Option<i64>,
}

/// `POST /peer/teams/roles/{binding}/deliverables`: the files a task of a
/// role that works in place here names to deliver, each as it is in the
/// role's checkout here — its worktree, else its folder — as a folder's
/// files are checked on the lead's computer (`code::in_folder`: inside the
/// checkout once links are resolved, a regular file, not empty, written
/// since the task was first handed out). Nothing is read but their size,
/// time and, up to 5 MiB, their SHA-256. The lead's computer needs this
/// computer's `run` and `control` grants, as for the diff.
pub async fn deliverables(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: DeliverablesBody,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if r.in_place.is_none() {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role works at your computer's code: its work is on your computer.",
        ));
    }
    check_control(state, ctx)?;
    if b.paths.len() > code::MAX_DELIVERABLES || !b.paths.iter().all(|p| code::safe_rel_path(p)) {
        return Err(ApiError::unprocessable(
            "invalid_deliverables",
            format!(
                "A task's deliverables are at most {} relative paths, each inside the role's \
                 folder.",
                code::MAX_DELIVERABLES
            ),
        ));
    }
    let Some((at, _)) = checkout_in_place(&r) else {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role has no folder here.",
        ));
    };
    let (paths, since) = (b.paths, b.since);
    let read = tokio::task::spawn_blocking(move || code::in_folder(&at, &paths, since))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    match read {
        Ok(found) => Ok(json!({ "delivered": found })),
        Err(e) => Err(ApiError::unprocessable(
            "folder_unreadable",
            format!(
                "The role's folder on {} could not be read: {e}",
                m::this_name(state)
            ),
        )),
    }
}

/// `POST /peer/teams/roles/{binding}/deliverable`'s body: one file a task
/// of a role that works in place here delivered.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverableBody {
    /// Relative to the role's checkout here.
    pub path: String,
}

/// The file a lead asks for (`path`, relative to the role's checkout here):
/// that checkout, once the role works in place here, the lead's computer has
/// this one's `control` grant besides, and the name is none that usually
/// holds secrets.
fn asked_for(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    path: &str,
) -> ApiResult<PathBuf> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if r.in_place.is_none() {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role works at your computer's code: its work is on your computer.",
        ));
    }
    check_control(state, ctx)?;
    if !code::safe_rel_path(path) {
        return Err(ApiError::unprocessable(
            "invalid_deliverables",
            "A task's deliverable is a relative path inside the role's folder.",
        ));
    }
    refuse_secret(state, path)?;
    let at = checkout_in_place(&r).map(|(at, _)| at);
    at.ok_or_else(|| ApiError::conflict("role_not_in_place", "That role has no folder here."))
}

/// A file whose name usually holds secrets is never shown to another
/// computer.
fn refuse_secret(state: &AppState, path: &str) -> ApiResult<()> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match crate::extension::upload::secret_file(name) {
        true => Err(ApiError::forbidden(
            "deliverable_refused",
            format!(
                "{name} usually holds secrets: {} never shows it to another computer.",
                m::this_name(state)
            ),
        )),
        false => Ok(()),
    }
}

/// The file at `path` in the checkout `at`, at most `max` bytes of it, where
/// it is one this computer shows another: never one that, once links are
/// resolved, is in a config directory or Mother Claude's data folder or has a
/// name that usually holds secrets.
async fn read_there(
    state: &AppState,
    at: PathBuf,
    path: &str,
    max: u64,
) -> ApiResult<code::FileRead> {
    let this = m::this_name(state);
    let rel = path.to_string();
    let read = tokio::task::spawn_blocking(move || code::read_in_folder(&at, &rel, max))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| {
            ApiError::unprocessable(
                "folder_unreadable",
                format!("The role's folder on {this} could not be read: {e}"),
            )
        })?;
    let forbidden = crate::extension::upload::config_dirs(state);
    if read.real.as_deref().is_some_and(|real| {
        forbidden
            .iter()
            .any(|d| dunce::simplified(real).starts_with(d))
    }) {
        return Err(ApiError::forbidden(
            "deliverable_refused",
            format!(
                "{path} is in a Claude Code configuration folder or Mother Claude's own data on \
                 {this}: never shown."
            ),
        ));
    }
    if let Some(real) = &read.real {
        refuse_secret(state, &real.to_string_lossy())?;
    }
    Ok(read)
}

/// How long the lead's computer waits here for a large file's SHA-256: it
/// asks again for one that takes longer.
const HASH_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

/// `POST /peer/teams/roles/{binding}/deliverable`: one file a task of a
/// role that works in place here delivered, as it is in the role's
/// checkout here now (`code::read_in_folder`: inside the checkout once
/// links are resolved, a regular file) — `{state, size, sha256, hashing,
/// data, head}`, the bytes of a text or a picture that is shown in base64, the
/// first ones of any other, whose SHA-256 may take longer than this answer
/// (`hashing`: ask again) — for the lead's computer to show
/// (`orchestration::deliverables`). Never a
/// file whose name usually holds secrets, or one in a config directory or
/// Mother Claude's data folder here (`403 deliverable_refused`). The lead's
/// computer needs this computer's `run` and `control` grants, as for the
/// diff.
pub async fn deliverable(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: DeliverableBody,
) -> ApiResult<Value> {
    use base64::Engine as _;
    let at = asked_for(state, ctx, from, binding, &b.path)?;
    let mut read = read_there(state, at, &b.path, code::READ_MAX).await?;
    // Only what is shown comes with the answer, which is to be there soon: the
    // rest in parts, once somebody plays or saves it.
    use crate::orchestration::deliverables::{image_mime, TEXT_MAX};
    let shown = |b: &Vec<u8>| b.len() <= TEXT_MAX || image_mime(b).is_some();
    read.bytes = read.bytes.filter(shown);
    if let Some(real) = read.real.clone().filter(|_| read.sha256.is_none()) {
        let hash = tokio::task::spawn_blocking(move || code::hash_within(&real, HASH_WAIT))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        read.hashing = hash == code::Hash::Soon;
        read.sha256 = hash.known();
    }
    let in64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(json!({
        "state": read.state,
        "size": read.size,
        "sha256": read.sha256,
        "hashing": read.hashing,
        "data": read.bytes.as_deref().map(in64),
        "head": in64(&read.head),
    }))
}

/// `GET /peer/teams/roles/{binding}/deliverable/bytes`'s query: a part of
/// one of those files.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverableBytesQuery {
    pub path: String,
    #[serde(default)]
    pub offset: u64,
}

/// `GET /peer/teams/roles/{binding}/deliverable/bytes?path=&offset=`: up to
/// 8 MiB of such a file from `offset`, for the lead's computer to play or
/// save a larger one. As [`deliverable`] is refused, so is this.
pub async fn deliverable_bytes(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    q: DeliverableBytesQuery,
) -> ApiResult<Vec<u8>> {
    use crate::machines::chunks;
    let at = asked_for(state, ctx, from, binding, &q.path)?;
    let read = read_there(state, at, &q.path, 0).await?;
    let Some(real) = read.real.filter(|_| read.size > 0) else {
        return Err(ApiError::not_found(
            "deliverable_not_found",
            "That file is not there any more.",
        ));
    };
    let offset = q.offset.min(read.size);
    let n = usize::try_from(read.size - offset).unwrap_or(usize::MAX);
    let n = n.min(chunks::CHUNK);
    tokio::task::spawn_blocking(move || chunks::read_chunk(&real, offset, n))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder another computer names is a plain path: one that climbs
    /// (`..`) would be asked about under the name of a folder it only
    /// passes through, a trusted one for instance.
    #[test]
    fn a_folder_another_computer_names_is_a_plain_path() {
        for ok in [
            "/Users/me/app",
            r"D:\code\shop-api",
            "D:/code/shop.api",
            "/a/b..c",
        ] {
            assert!(path_shaped(ok), "{ok}");
        }
        for bad in [
            "",
            "  ",
            "/Users/me/app/../other",
            "/Users/me/app/..",
            "/Users/me/./app",
            r"D:\code\app\..\other",
            "/Users/me/a\u{7}pp",
        ] {
            assert!(!path_shaped(bad), "{bad:?}");
        }
        assert!(!path_shaped(&"a".repeat(4097)));
    }
}
