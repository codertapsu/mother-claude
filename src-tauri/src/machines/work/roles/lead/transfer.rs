//! The code that travels for a role on another computer: the lead's going
//! there ([`send_code`]) and what the role did landing here as its branch
//! ([`land`]). A role that works in place there has none of it
//! ([`super::place`]).

use super::*;

/// How long a `task_done` waits for its branch before it finishes anyway
/// (the branch then lands in the background and the task records it).
const LAND_WAIT: Duration = Duration::from_secs(80);

/// The lead's code, snapshotted and sent (part 2's transfer): `begin`, then
/// each file in chunks from what arrived there. `at`: this commit of it
/// instead of its folder as it is ([`code::SnapshotRequest::at`]).
#[allow(clippy::too_many_arguments)]
pub(super) async fn send_code(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    machine: &str,
    binding: &str,
    secret: Option<&str>,
    top: &Path,
    at: Option<String>,
    haves: Vec<String>,
    acting: &str,
) -> Result<(), StartError> {
    let failed = |e: String| StartError::Failed(e);
    let dir = state
        .machines
        .work
        .roles
        .dir_of(binding)
        .map(|d| d.join(OUT_DIR))
        .ok_or_else(|| failed("This build has no data folder.".into()))?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
    crate::claude::transfer::private_dir(&dir);
    let this = m::this_name(state);
    let mut req = code::SnapshotRequest::new(binding, now().max(1) as u64, &this, dir.join("code"));
    req.haves = haves;
    req.at = at;
    req.chain = false;
    req.label = Some(format!(
        "{} team role {} from {}",
        code::safe_name(&team.label),
        role.id,
        code::safe_name(&this)
    ));
    let git = state.machines.moves.git();
    let (g, t) = (git.clone(), top.to_path_buf());
    let (meta, ours) = tokio::task::spawn_blocking(move || {
        let meta = code::snapshot(&g, &t, &req)?;
        let ours = code::haves(&g, &t, None)?;
        Ok::<_, code::CodeError>((meta, ours.haves))
    })
    .await
    .map_err(|e| failed(e.to_string()))?
    .map_err(|e| failed(format!("The project's code could not be snapshotted: {e}")))?;
    let d = dir.clone();
    let files =
        tokio::task::spawn_blocking(move || crate::machines::work::source::files_of(&d, &meta))
            .await
            .map_err(|e| failed(e.to_string()))?
            .map_err(failed)?;
    let begun = call(
        state,
        machine,
        "POST",
        "/peer/teams/roles",
        Some(&json!({
            "binding": binding,
            "secret": secret,
            "team": team.id,
            "teamLabel": team.label,
            "role": role.id,
            "roleTitle": role.title,
            "project": team.project_of(&role.id),
            "projectName": crate::machines::setup::folders::name_of(&team.project_of(&role.id)),
            "haves": ours,
            "files": files,
        })),
        acting,
        CALL,
    )
    .await
    .map_err(|e| failed(e.message))?;
    let have = |name: &str| -> u64 {
        begun
            .get("files")
            .and_then(Value::as_array)
            .and_then(|l| l.iter().find(|f| f["name"] == name))
            .and_then(|f| f["have"].as_u64())
            .unwrap_or(0)
    };
    let peer = m::peer_name(state, machine);
    for f in &files {
        let fname = f["name"].as_str().unwrap_or_default().to_string();
        let size = f["size"].as_u64().unwrap_or(0);
        let Some(path) = moves::file_path(&dir, &fname) else {
            continue;
        };
        let mut offset = have(&fname).min(size);
        while offset < size {
            let n = ((size - offset) as usize).min(chunks::CHUNK);
            let p = path.clone();
            let bytes = tokio::task::spawn_blocking(move || chunks::read_chunk(&p, offset, n))
                .await
                .map_err(|e| failed(e.to_string()))?
                .map_err(|e| failed(e.to_string()))?;
            let url = format!("/peer/teams/roles/{binding}/files/{fname}?offset={offset}");
            offset = match chunks::put(state, machine, &url, bytes, acting).await {
                Ok(s) => s,
                Err(PutError::Offline(e)) => {
                    return Err(failed(format!("{peer} can't be reached right now: {e}")))
                }
                Err(PutError::Odd) => return Err(failed(format!("{peer} answered oddly."))),
                Err(PutError::Refused(status, v)) => {
                    return Err(failed(moves::refusal(status, &v, &peer).message))
                }
            };
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// One file of result `seq`, in chunks, checked whole.
async fn fetch_file(
    state: &AppState,
    r: &RemoteSlot,
    seq: u32,
    f: &FileSpec,
    in_dir: &Path,
) -> Result<(), String> {
    let path = moves::file_path(in_dir, &f.name).ok_or("a file has no place")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = chunks::part_of(&path);
    let _ = std::fs::remove_file(&part);
    let acting = m::acting::machine_header(&m::this_name(state), false);
    let mut offset = 0u64;
    while offset < f.size {
        let url = format!(
            "/peer/teams/roles/{}/result/files/{}?seq={seq}&offset={offset}",
            r.binding, f.name
        );
        let got = m::transport::request_raw(
            state,
            &r.machine,
            "GET",
            &url,
            &[(m::acting::HEADER, acting.clone())],
            axum::body::Bytes::new(),
            chunks::CHUNK_TIMEOUT,
        )
        .await;
        let bytes = match got {
            Ok((200, _, b)) if !b.is_empty() && b.len() <= chunks::CHUNK => b,
            Ok((status, _, _)) => {
                let _ = std::fs::remove_file(&part);
                return Err(format!("it answered {status}"));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
        };
        let n = bytes.len() as u64;
        if offset + n > f.size {
            let _ = std::fs::remove_file(&part);
            return Err("a file is longer than it said".into());
        }
        let p = part.clone();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)?;
            file.write_all(&bytes)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        offset += n;
    }
    let (d, size, sha) = (path.clone(), f.size, f.sha256.clone());
    tokio::task::spawn_blocking(move || chunks::finish(&d, size, &sha))
        .await
        .map_err(|e| e.to_string())?
}

/// The role's newest result there, fetched and made its task's branch here —
/// `refs/heads/mother-claude/<computer>/<team>/<role>-<task>`, never checked
/// out, never merged, moved only forward — and the board's task it was made
/// for records it. `Err`: why it is not the branch (yet).
pub async fn land(state: &AppState, team_id: &str, role: &str) -> Result<RemoteWork, String> {
    land_once(state, team_id, role, None)
        .await
        .unwrap_or_else(|| Err("Its work is being taken already.".into()))
}

/// [`land`], for the `task_done` of task `done` when there is one; `None`:
/// its work is being taken by another call right now.
async fn land_once(
    state: &AppState,
    team_id: &str,
    role: &str,
    done: Option<u64>,
) -> Option<Result<RemoteWork, String>> {
    let taking = || {
        state
            .machines
            .work
            .roles
            .landing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    };
    // (Read again by every call: what one before it took is in the slot.)
    let Some(binding) = state
        .teams
        .get(team_id)
        .and_then(|t| t.slot(role).remote)
        .map(|r| r.binding)
    else {
        return Some(Err("The role runs here.".into()));
    };
    if !taking().insert(binding.clone()) {
        return None;
    }
    let out = match state.teams.get(team_id) {
        None => Err("The team is gone.".to_string()),
        Some(team) => match team.slot(role).remote {
            Some(r) if r.in_place => {
                Err("The role works in a folder of its computer: its work stays there.".into())
            }
            Some(r) => land_inner(state, &team, role, &r, done).await,
            None => Err("The role runs here.".into()),
        },
    };
    taking().remove(&binding);
    Some(out)
}

/// What the `task_done` of task `done` is told when the newest result is
/// here already: that task's own work, as the board keeps it (another look
/// took it first, or the answer to an earlier `task_done` was lost) — else
/// that nothing came with it.
fn here_already(
    state: &AppState,
    team: &Team,
    r: &RemoteSlot,
    name: String,
    done: Option<u64>,
) -> RemoteWork {
    let own = done.and_then(|id| {
        state
            .teams
            .boards
            .read(&team.project, |b| b.get(id).and_then(|t| t.remote.clone()))
            .filter(|w| w.tip.is_some() && w.tip == r.tip)
    });
    own.unwrap_or_else(|| RemoteWork {
        machine: r.machine.clone(),
        machine_name: name,
        note: Some(match &r.branch {
            Some(b) => format!("Nothing new since its last result, which is the branch {b}."),
            None => "Nothing new since its last result.".to_string(),
        }),
        at: now(),
        ..Default::default()
    })
}

async fn land_inner(
    state: &AppState,
    team: &Team,
    role: &str,
    r: &RemoteSlot,
    done: Option<u64>,
) -> Result<RemoteWork, String> {
    let name = m::peer_name(state, &r.machine);
    let info = call(
        state,
        &r.machine,
        "GET",
        &format!("/peer/teams/roles/{}/result", r.binding),
        None,
        &m::acting::machine_header(&m::this_name(state), false),
        CALL,
    )
    .await
    .map_err(|e| e.message)?;
    let seq = info.get("seq").and_then(Value::as_u64).unwrap_or(0) as u32;
    if seq <= r.landed {
        return Ok(here_already(state, team, r, name, done));
    }
    let task = info.get("task").and_then(Value::as_u64);
    let last: TaskTip = info
        .get("last")
        .and_then(|l| serde_json::from_value(l.clone()).ok())
        .filter(|l: &TaskTip| l.validate().is_ok())
        .ok_or_else(|| format!("{name}'s result could not be read."))?;
    let base = info
        .get("base")
        .and_then(Value::as_str)
        .filter(|b| code::is_oid(b))
        .map(str::to_string)
        .ok_or_else(|| format!("{name}'s result could not be read."))?;
    let files: Vec<FileSpec> = info
        .get("files")
        .and_then(|f| serde_json::from_value(f.clone()).ok())
        .unwrap_or_default();
    let branch = code::role_branch(&name, &team.label, role, task)
        .ok_or("The role's branch could not be named.")?;
    let dir = state
        .machines
        .work
        .roles
        .dir_of(&r.binding)
        .ok_or("This build has no data folder.")?;
    let in_dir = dir.join(IN_DIR).join(seq.to_string());
    let _ = std::fs::remove_dir_all(&in_dir);
    std::fs::create_dir_all(&in_dir).map_err(|e| e.to_string())?;
    crate::claude::transfer::private_dir(&in_dir);
    for f in &files {
        let ok_name = moves::file_path(&in_dir, &f.name).is_some()
            && f.name != crate::claude::backup::session_pack::FILE
            && f.name != moves::ignored::FILE
            && f.sha256.len() == 64;
        if !ok_name {
            let _ = std::fs::remove_dir_all(&in_dir);
            return Err(format!(
                "{name}'s result named a file this computer does not take."
            ));
        }
        if let Err(e) = fetch_file(state, r, seq, f, &in_dir).await {
            let _ = std::fs::remove_dir_all(&in_dir);
            return Err(format!("{name}'s result could not be fetched: {e}"));
        }
    }
    let git = state.machines.moves.git();
    // Its branch lands in the repository its code came from: its folder
    // here.
    let (project, code_dir, binding, b, tip, base2) = (
        PathBuf::from(team.project_of(role)),
        in_dir.join("code"),
        r.binding.clone(),
        branch.clone(),
        last.tip.clone(),
        base.clone(),
    );
    let landed = tokio::task::spawn_blocking(move || {
        let top = code::top_of(&git, &project).map_err(TaskBranchError::Failed)?;
        code::land_task_branch(&git, &top, &code_dir, &binding, &b, &tip, &base2)
    })
    .await
    .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&in_dir);
    // Where this work began here: the last result's commit when the role
    // went on from it, else the code the role got.
    let from = {
        let (git, project) = (
            state.machines.moves.git(),
            PathBuf::from(team.project_of(role)),
        );
        let (prev, got, tip) = (r.tip.clone(), base.clone(), last.tip.clone());
        tokio::task::spawn_blocking(move || {
            let holds = |b: &str, a: &str| code::contains(&git, &project, a, b).unwrap_or(false);
            prev.filter(|p| code::is_oid(p) && holds(p, &got) && holds(&tip, p))
                .unwrap_or(got)
        })
        .await
        .unwrap_or_else(|_| base.clone())
    };
    let short = code::short_branch(&branch).to_string();
    let mut work = RemoteWork {
        machine: r.machine.clone(),
        machine_name: name.clone(),
        branch: None,
        tip: None,
        commits: 0,
        files: 0,
        uncommitted: false,
        note: None,
        at: now(),
        ..Default::default()
    };
    match landed {
        Ok((_, l)) => {
            work.branch = Some(short.clone());
            work.tip = Some(last.tip.clone());
            work.base = Some(from);
            work.commits = l.commits;
            work.files = l.files;
            work.uncommitted = l.uncommitted;
        }
        Err(e @ (TaskBranchError::CheckedOut { .. } | TaskBranchError::Diverged { .. })) => {
            let c = &last.tip[..12.min(last.tip.len())];
            work.tip = Some(last.tip.clone());
            work.base = Some(from);
            work.note = Some(format!(
                "{e} Its newer work is commit {c} (`git branch <name> {c}` makes a branch of it)."
            ));
        }
        Err(TaskBranchError::Failed(e)) => {
            return Err(format!("Its work could not be taken here: {e}"));
        }
    }
    // Taken: the slot says so (and the other computer hears it with the
    // next look), and the task it was made for records it.
    let w = work.clone();
    let seq_landed = seq;
    state.teams.update(&team.id, |t| {
        if let Some(rs) = t.roles.get_mut(role).and_then(|s| s.remote.as_mut()) {
            if rs.binding == r.binding {
                rs.landed = rs.landed.max(seq_landed);
                if w.branch.is_some() {
                    rs.branch = w.branch.clone();
                    rs.tip = w.tip.clone();
                }
                rs.branch_note = w.note.clone();
            }
        }
    });
    if let Some(task) = task {
        let w = work.clone();
        let changed = state.teams.boards.mutate(&team.project, |b| {
            Ok::<_, crate::orchestration::board::BoardError>(b.set_remote(task, w, now()))
        });
        if let Ok(Some(t)) = changed {
            crate::orchestration::delegation::publish_task(state, &team.id, &t);
        }
    }
    audit(
        state,
        "team.remote.result",
        team,
        role,
        r,
        json!({
            "branch": work.branch,
            "commits": work.commits,
            "files": work.files,
            "task": task,
        }),
    );
    crate::orchestration::delegation::publish_team(state, &team.id).await;
    Ok(work)
}

/// The work of the `task_done` of task `done`, made its branch before the
/// task finishes — within [`LAND_WAIT`]; past it the branch lands in the
/// background and the task records it then.
pub(super) async fn land_for_done(
    state: &AppState,
    team_id: &str,
    role: &str,
    r: &RemoteSlot,
    done: Option<u64>,
) -> RemoteWork {
    let (st, t, ro) = (state.clone(), team_id.to_string(), role.to_string());
    let job = tokio::spawn(async move {
        loop {
            // A look at the role may be taking it at this moment.
            if let Some(out) = land_once(&st, &t, &ro, done).await {
                return out;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    let name = m::peer_name(state, &r.machine);
    let pending = |note: String| RemoteWork {
        machine: r.machine.clone(),
        machine_name: name.clone(),
        note: Some(note),
        at: now(),
        ..Default::default()
    };
    match tokio::time::timeout(LAND_WAIT, job).await {
        Ok(Ok(Ok(w))) => w,
        Ok(Ok(Err(why))) => pending(why),
        Ok(Err(e)) => pending(e.to_string()),
        // Still on its way: the task's review waits a while for it.
        Err(_) => RemoteWork {
            pending: true,
            ..pending(format!(
                "Its work is still on its way from {name}: the task records its branch once it \
                 is here."
            ))
        },
    }
}
