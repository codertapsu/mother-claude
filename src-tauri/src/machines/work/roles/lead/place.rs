//! A role that works in place on another computer, as its lead sees it: the
//! folder's computer, where the role's work starts and stands there, and
//! what is read there of a task (its diff, the files it delivers).

use super::*;

/// The paired computer a role's own folder is on, ready to run it there in
/// place, or why not in the user's words: still paired, a Mother Claude
/// that runs roles in place (listed, never assumed: an older one would run
/// it on a copy of the lead's code instead), Machines on, online, its `run`
/// **and** `control` grants for this computer — a session in a real folder
/// of that computer is what `control` allows — and its `dangerous` grant
/// for a role without permission prompts.
pub(super) fn resolve_in_place(
    state: &AppState,
    role: &RoleDef,
    machine: &str,
    folder: &str,
) -> Result<crate::machines::store::PeerRecord, String> {
    let Some(peer) = state.machines.store_read(|f| f.peer(machine).cloned()) else {
        return Err(format!(
            "The {} role's folder ({folder}) is on a computer that is no longer paired with \
             this one: pair it again in Computers.",
            role.title
        ));
    };
    let name = peer.display_name().to_string();
    if let Some(spec) = role
        .machine_spec()
        .filter(|s| !super::super::spec_names(state, s, machine))
    {
        return Err(format!(
            "The {} role's folder is on {name}, and the role names another computer ({spec}): a \
             role runs where its folder is.",
            role.title
        ));
    }
    if !peer
        .capabilities
        .iter()
        .any(|c| c == super::super::IN_PLACE)
    {
        return Err(super::super::in_place_update(&name));
    }
    if let Some(why) = why_not(state, &peer) {
        return Err(why);
    }
    let lan = state.machines.link(&peer.id).path == Some(m::transport::PathKind::Lan);
    let this = m::this_name(state);
    let over = if lan { "" } else { " over the internet" };
    if peer
        .their_grants
        .is_some_and(|g| !g.allows(Grant::Control, lan))
    {
        return Err(format!(
            "The {} role works in {folder} on {name} itself, which needs {name}'s Drive \
             permission for this computer{over}: on {name}, open Computers, press Change on \
             {this}'s card and tick Drive.",
            role.title
        ));
    }
    if crate::claude::owned::is_dangerous_mode(Some(role.mode()))
        && peer
            .their_grants
            .is_some_and(|g| !g.allows(Grant::Dangerous, lan))
    {
        return Err(format!(
            "The {} role runs in {} on {name}, which needs {name}'s Dangerous permission for \
             this computer: on {name}, open Computers, press Change on {this}'s card and tick \
             Dangerous.",
            role.title,
            role.mode(),
        ));
    }
    Ok(peer)
}

/// A new binding of a role that works in place, made known on its
/// computer: the binding's secret and where it works, no code (`POST
/// /peer/teams/roles` without files). That computer checks the folder as a
/// session start there would.
#[allow(clippy::too_many_arguments)]
pub(super) async fn begin_in_place(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    machine: &str,
    binding: &str,
    secret: &str,
    place: &InPlace,
    acting: &str,
) -> Result<(), StartError> {
    let project = team.project_of(&role.id);
    call(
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
            "project": project,
            "projectName": crate::machines::setup::folders::name_of(&project),
            "inPlace": place,
            "account": account_ask(state, team, &role.id),
        })),
        acting,
        CALL,
    )
    .await
    .map(|_| ())
    .map_err(|e| StartError::Refused(e.message))
}

/// How long the lead waits to hear where a role in place is before it
/// hands it a task (it is handed the task all the same).
const HEAD_WAIT: Duration = Duration::from_secs(15);

/// Where a role that works in place is on its computer now: the commit its
/// checkout is at there (`?head=true` on its status), where the work of a
/// task handed to it starts. `None`: not in place, or that computer could
/// not say (unreachable, no commit there, or a Mother Claude that does not
/// say yet).
pub async fn head_there(state: &AppState, team: &Team, role: &str) -> Option<String> {
    let r = team.slot(role).remote.filter(|r| r.in_place)?;
    let path = format!("/peer/teams/roles/{}?head=true", r.binding);
    let v = call(
        state,
        &r.machine,
        "GET",
        &path,
        None,
        &acting(state, team),
        HEAD_WAIT,
    )
    .await
    .ok()?;
    v.get("head")
        .and_then(Value::as_str)
        .filter(|h| code::is_oid(h))
        .map(str::to_string)
}

/// How long a `task_done` waits for the computer a role works on in place
/// to check the files its task delivers.
const DELIVERED_WAIT: Duration = Duration::from_secs(15);

/// The files a task names to deliver, checked in the folder of a role that
/// works in place on another computer, there (`POST /peer/teams/roles/
/// {binding}/deliverables`): each as it is in the role's checkout there, as
/// a folder's files are checked here (`code::in_folder`; `since`: when the
/// task was first handed out). `Err`, in the user's words: that computer
/// does not check them (it does not list [`super::super::DELIVERABLES`]), cannot
/// be reached, or refused. Only the paths asked are taken, once each.
pub async fn deliverables(
    state: &AppState,
    team: &Team,
    role: &str,
    paths: &[String],
    since: Option<i64>,
) -> Result<Vec<code::FileCheck>, String> {
    let Some(r) = team.slot(role).remote.filter(|r| r.in_place) else {
        return Err(format!(
            "The {role} role's work is in a folder of another computer, where it has no session \
             now."
        ));
    };
    let name = m::peer_name(state, &r.machine);
    let checks = state
        .machines
        .store_read(|f| {
            f.peer(&r.machine).map(|p| {
                p.capabilities
                    .iter()
                    .any(|c| c == super::super::DELIVERABLES)
            })
        })
        .unwrap_or(false);
    if !checks {
        return Err(format!(
            "Update Mother Claude on {name}: it does not check the files a task delivers yet."
        ));
    }
    let body = json!({ "paths": paths, "since": since });
    let path = format!("/peer/teams/roles/{}/deliverables", r.binding);
    let answer = moves::call(
        state,
        &r.machine,
        "POST",
        &path,
        Some(&body),
        &acting(state, team),
        DELIVERED_WAIT,
    )
    .await;
    let v = match answer {
        Ok((200, v)) => v,
        Ok((s, v)) => return Err(moves::refusal(s, &v, &name).message),
        Err(e) => return Err(format!("{name} can't be reached right now ({e}).")),
    };
    let found: Vec<code::FileCheck> = v
        .get("delivered")
        .and_then(|d| serde_json::from_value(d.clone()).ok())
        .ok_or_else(|| format!("{name}'s answer could not be read."))?;
    let mut out: Vec<code::FileCheck> = Vec::new();
    for f in found {
        if paths.contains(&f.path) && !out.iter().any(|o| o.path == f.path) {
            out.push(f);
        }
    }
    Ok(out)
}

/// How long a look at a file there waits for it: a picture of 5 MB may come over
/// a slow relay.
const READ_WAIT: Duration = Duration::from_secs(60);

/// One file a task of a role that works in place on another computer
/// delivered, read there (`POST /peer/teams/roles/{binding}/deliverable`)
/// as it is in the role's checkout there now, at most 5 MiB of it: for
/// this computer to show (`orchestration::deliverables`). `Err` keeps that
/// computer's refusal (`deliverable_refused`: a name that usually holds
/// secrets, a place of Claude Code's or Mother Claude's there); else, as
/// `deliverable_elsewhere`, why it cannot read it (not updated, not
/// reached). Nothing of the answer is taken but a file's state, its size,
/// a SHA-256 and at most 5 MiB of bytes.
pub async fn deliverable(
    state: &AppState,
    team: &Team,
    role: &str,
    path: &str,
) -> Result<code::FileRead, ApiError> {
    use base64::Engine as _;
    let elsewhere = |message: String| ApiError::conflict("deliverable_elsewhere", message);
    let Some(r) = team.slot(role).remote.filter(|r| r.in_place) else {
        return Err(elsewhere(format!(
            "The {role} role's work is in a folder of another computer, where it has no session \
             now."
        )));
    };
    let name = m::peer_name(state, &r.machine);
    let reads = state
        .machines
        .store_read(|f| {
            f.peer(&r.machine).map(|p| {
                p.capabilities
                    .iter()
                    .any(|c| c == super::super::DELIVERABLES)
            })
        })
        .unwrap_or(false);
    if !reads {
        return Err(elsewhere(format!(
            "Update Mother Claude on {name}: it does not show the files a task delivers yet."
        )));
    }
    // (Off, this computer uses none of the others.)
    m::using(state).map_err(|e| elsewhere(e.message))?;
    let body = json!({ "path": path });
    let at = format!("/peer/teams/roles/{}/deliverable", r.binding);
    let answer = moves::call(
        state,
        &r.machine,
        "POST",
        &at,
        Some(&body),
        &acting(state, team),
        READ_WAIT,
    )
    .await;
    let v = match answer {
        Ok((200, v)) => v,
        Ok((s, v)) => {
            let e = moves::refusal(s, &v, &name);
            return Err(match e.code.as_str() {
                "deliverable_refused" => e,
                _ => elsewhere(e.message),
            });
        }
        Err(e) => {
            return Err(elsewhere(format!(
                "{name} can't be reached right now ({e})."
            )))
        }
    };
    let unreadable = || elsewhere(format!("{name}'s answer could not be read."));
    let file_state: code::FileState = v
        .get("state")
        .and_then(|s| serde_json::from_value(s.clone()).ok())
        .ok_or_else(unreadable)?;
    let size = v.get("size").and_then(Value::as_u64).unwrap_or(0);
    let sha256 = v
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let bytes = match v.get("data").and_then(Value::as_str) {
        // Never more than a read here holds: base64 is 4 bytes for 3.
        Some(d) if d.len() as u64 <= code::READ_MAX.div_ceil(3) * 4 => Some(
            base64::engine::general_purpose::STANDARD
                .decode(d)
                .map_err(|_| unreadable())?,
        ),
        Some(_) => return Err(unreadable()),
        None => None,
    };
    let sha256 = match &bytes {
        // What came is what is shown: its hash is this computer's own.
        Some(b) => Some(crate::claude::secrets::sha256_hex(b)),
        None => sha256,
    };
    // The first bytes of a larger one, from a computer that hands it over.
    let first = v.get("head").and_then(Value::as_str);
    let first = first.filter(|h| h.len() <= code::HEAD * 2);
    let first = first.and_then(|h| base64::engine::general_purpose::STANDARD.decode(h).ok());
    let head = match &bytes {
        Some(b) => b[..b.len().min(code::HEAD)].to_vec(),
        None => first.unwrap_or_default(),
    };
    Ok(code::FileRead {
        state: file_state,
        size,
        bytes,
        sha256,
        hashing: v.get("hashing").and_then(Value::as_bool).unwrap_or(false),
        head,
        ..code::FileRead::default()
    })
}

/// Whether the computer role `role` works in place on hands over a file a
/// task delivered whatever its size ([`super::super::DELIVERABLE_BYTES`]).
pub fn hands_over(state: &AppState, team: &Team, role: &str) -> bool {
    let has = |machine: &str| {
        state.machines.store_read(|f| {
            f.peer(machine).is_some_and(|p| {
                let mut all = p.capabilities.iter();
                all.any(|c| c == super::super::DELIVERABLE_BYTES)
            })
        })
    };
    let there = team.slot(role).remote.filter(|r| r.in_place);
    there.is_some_and(|r| has(&r.machine))
}

/// Brings such a file (`path`, `size` bytes, its SHA-256 as that computer
/// said) to `to`: in parts, and taken only whole and as announced. What had
/// arrived when the connection was lost goes on from there.
pub async fn bring_deliverable(
    state: &AppState,
    team: &Team,
    role: &str,
    path: &str,
    (size, sha256): (u64, &str),
    to: &std::path::Path,
) -> Result<(), ApiError> {
    use crate::machines::chunks;
    let elsewhere = |message: String| ApiError::conflict("deliverable_elsewhere", message);
    let Some(r) = team.slot(role).remote.filter(|r| r.in_place) else {
        return Err(elsewhere(format!(
            "The {role} role has no session there now."
        )));
    };
    let name = m::peer_name(state, &r.machine);
    let named: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
    let at = format!("/peer/teams/roles/{}/deliverable/bytes", r.binding);
    let mut offset = chunks::have(to);
    if offset > size {
        let _ = std::fs::remove_file(chunks::part_of(to));
        offset = 0;
    }
    while offset < size {
        m::using(state).map_err(|e| elsewhere(e.message))?;
        let part = format!("{at}?path={named}&offset={offset}");
        let headers = [(m::acting::HEADER, acting(state, team))];
        let got = m::transport::request_raw(
            state,
            &r.machine,
            "GET",
            &part,
            &headers,
            axum::body::Bytes::new(),
            chunks::CHUNK_TIMEOUT,
        );
        let bytes = match got.await {
            Ok((200, _, b)) if !b.is_empty() => b,
            Ok((s, _, b)) => {
                let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
                return Err(elsewhere(moves::refusal(s, &v, &name).message));
            }
            Err(e) => {
                return Err(elsewhere(format!(
                    "{name} can't be reached right now ({e})."
                )))
            }
        };
        let to = to.to_path_buf();
        let written =
            tokio::task::spawn_blocking(move || chunks::append(&to, offset, &bytes, size));
        offset = written
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| ApiError::internal(format!("{path} could not be kept here: {e:?}")))?;
    }
    let (to, sha) = (to.to_path_buf(), sha256.to_string());
    let whole = tokio::task::spawn_blocking(move || {
        chunks::finish(&to, size, &sha).inspect_err(|_| {
            let _ = std::fs::remove_file(chunks::part_of(&to));
        })
    });
    whole
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| elsewhere(format!("{path} did not come whole from {name}: {e}")))
}

/// The diff of a task's work in the folder of a role that works in place on
/// another computer, read there (`POST /peer/teams/roles/{binding}/diff`):
/// from `base` to `head` — both read there, as the task was handed out and
/// at its `task_done` — or, with no `head`, up to where the role's checkout
/// is now (`true`). Nothing of the answer reaches anyone before it is
/// checked: the commits asked for, and no more files or patch bytes than a
/// diff read here holds.
pub async fn diff(
    state: &AppState,
    team: &Team,
    role: &str,
    base: &str,
    head: Option<&str>,
    files: &[String],
    max: Option<usize>,
) -> Result<(code::RangeDiff, bool), DiffError> {
    let Some(r) = team.slot(role).remote.filter(|r| r.in_place) else {
        return Err(DiffError::Elsewhere(format!(
            "The {role} role's work is in a folder of another computer, where it has no session \
             now: its diff cannot be read from here."
        )));
    };
    let name = m::peer_name(state, &r.machine);
    // A budget past the largest is the largest, as for a diff read here.
    let max = max.map(|n| n.min(code::MAX_BUDGET));
    let body = json!({ "base": base, "head": head, "files": files, "max": max });
    let path = format!("/peer/teams/roles/{}/diff", r.binding);
    let answer = moves::call(
        state,
        &r.machine,
        "POST",
        &path,
        Some(&body),
        &acting(state, team),
        CALL,
    )
    .await;
    let v = match answer {
        Ok((200, v)) => v,
        Ok((404, v)) if v.pointer("/error/code").is_none() => {
            return Err(DiffError::Elsewhere(format!(
                "Update Mother Claude on {name}: it does not read the diff of a task's work for \
                 another computer yet."
            )))
        }
        Ok((s, v)) => {
            let e = moves::refusal(s, &v, &name);
            return Err(match e.code.as_str() {
                "invalid_diff" => DiffError::Invalid(e.message),
                "commit_unknown" | "not_a_git_repository" | "no_head" | "git_failed" => {
                    DiffError::Failed(e.message)
                }
                _ => DiffError::Elsewhere(e.message),
            });
        }
        Err(e) => {
            return Err(DiffError::Elsewhere(format!(
                "The task's work is in a folder of {name}, which can't be reached right now \
                 ({e})."
            )))
        }
    };
    let diff = v
        .get("diff")
        .and_then(|d| serde_json::from_value::<code::RangeDiff>(d.clone()).ok())
        .filter(|d| diff_fits(d, base, head, max))
        .ok_or_else(|| DiffError::Failed(format!("{name}'s answer could not be read.")))?;
    let now = head.is_none() && v.get("now").and_then(Value::as_bool) == Some(true);
    Ok((diff, now))
}

/// Whether another computer's diff is the one asked for, and no larger than
/// one read here: from `base` to `head` (any full id up to where its
/// checkout is now), at most [`code::MAX_FILES`] files, patches within the
/// budget.
fn diff_fits(d: &code::RangeDiff, base: &str, head: Option<&str>, max: Option<usize>) -> bool {
    let budget = max.unwrap_or(code::DEFAULT_BUDGET).min(code::MAX_BUDGET);
    let patches: usize = d
        .files
        .iter()
        .filter_map(|f| f.patch.as_ref())
        .map(String::len)
        .sum();
    d.base == base
        && head.map_or(code::is_oid(&d.head), |h| d.head == h)
        && d.files.len() <= code::MAX_FILES
        && d.omitted.len() <= code::MAX_FILES
        && patches <= budget
}

/// What a role in place said of its folder at `task_done`, as the board
/// keeps it: only a branch and a commit git could have named, and a path
/// without control characters. Nothing of it names anything on this
/// computer.
pub(super) fn work_in_place(state: &AppState, r: &RemoteSlot, w: &WorkThere) -> RemoteWork {
    work_there_as_kept(&r.machine, m::peer_name(state, &r.machine), w, now())
}

/// [`work_in_place`], for the computer `machine` called `name`.
fn work_there_as_kept(machine: &str, name: String, w: &WorkThere, at: i64) -> RemoteWork {
    let branch = w
        .branch
        .as_deref()
        .filter(|b| code::valid_branch(b))
        .map(|b| code::short_branch(b).to_string());
    let tip = w.head.clone().filter(|h| code::is_oid(h));
    let folder: String = w
        .folder
        .chars()
        .filter(|c| !c.is_control())
        .take(4096)
        .collect();
    let note = if w.no_git {
        Some(format!(
            "Its folder on {name} is not a git repository: there is no branch or commit to name."
        ))
    } else if tip.is_none() {
        Some(format!("Its folder on {name} has no commit yet."))
    } else if branch.is_none() {
        Some(format!("No branch is checked out in its folder on {name}."))
    } else if w.changed > 0 {
        Some(format!(
            "{} there {} not committed.",
            match w.changed {
                1 => "1 tracked file".to_string(),
                n => format!("{n} tracked files"),
            },
            if w.changed == 1 { "is" } else { "are" }
        ))
    } else {
        None
    };
    RemoteWork {
        machine: machine.to_string(),
        machine_name: name,
        branch,
        tip,
        uncommitted: w.changed > 0,
        note,
        at,
        in_place: true,
        folder: Some(folder).filter(|f| !f.is_empty()),
        no_git: w.no_git,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a role in place says its work is: kept only as git could have
    /// named it, and never as anything of this computer.
    #[test]
    fn what_a_role_in_place_says_of_its_folder_is_kept_with_care() {
        let kept = |w: WorkThere| work_there_as_kept("m-win", "WIN-BOX".into(), &w, 7);
        let oid = "0123456789abcdef0123456789abcdef01234567";
        let good = kept(WorkThere {
            folder: "D:\\work\\api\\.claude\\worktrees\\windows".into(),
            branch: Some("refs/heads/worktree-windows".into()),
            head: Some(oid.into()),
            changed: 0,
            no_git: false,
        });
        assert!(good.in_place);
        assert_eq!(
            (good.machine.as_str(), good.machine_name.as_str()),
            ("m-win", "WIN-BOX")
        );
        assert_eq!(good.branch.as_deref(), Some("worktree-windows"));
        assert_eq!(good.tip.as_deref(), Some(oid));
        assert_eq!(
            good.folder.as_deref(),
            Some("D:\\work\\api\\.claude\\worktrees\\windows")
        );
        assert!(!good.uncommitted);
        assert_eq!(good.note, None);
        assert_eq!((good.commits, good.files, good.at), (0, 0, 7));
        // Nothing git would not name: no option, no other ref, no id that
        // is none, no control character.
        let odd = kept(WorkThere {
            folder: "/work/api\u{1b}[31m\n".into(),
            branch: Some("--upload-pack=x".into()),
            head: Some("HEAD~1".into()),
            changed: 3,
            no_git: false,
        });
        assert_eq!(odd.branch, None);
        assert_eq!(odd.tip, None);
        assert_eq!(odd.folder.as_deref(), Some("/work/api[31m"));
        assert!(odd.uncommitted);
        assert_eq!(
            odd.note.as_deref(),
            Some("Its folder on WIN-BOX has no commit yet.")
        );
        for (branch, why) in [
            ("refs/tags/v1", "a tag"),
            ("refs/heads/a..b", "a range"),
            ("worktree-windows", "not a full ref"),
        ] {
            let w = kept(WorkThere {
                branch: Some(branch.into()),
                head: Some(oid.into()),
                ..WorkThere::default()
            });
            assert_eq!(w.branch, None, "{why}");
            assert_eq!(
                w.note.as_deref(),
                Some("No branch is checked out in its folder on WIN-BOX."),
                "{why}"
            );
        }
        let many = kept(WorkThere {
            branch: Some("refs/heads/main".into()),
            head: Some(oid.into()),
            changed: 2,
            ..WorkThere::default()
        });
        assert_eq!(
            many.note.as_deref(),
            Some("2 tracked files there are not committed.")
        );
        let none = kept(WorkThere {
            folder: "/work/notes".into(),
            no_git: true,
            ..WorkThere::default()
        });
        assert_eq!((none.branch, none.tip), (None, None));
        assert!(none.no_git && !good.no_git);
        assert_eq!(
            none.note.as_deref(),
            Some(
                "Its folder on WIN-BOX is not a git repository: there is no branch or commit to \
                 name."
            )
        );
    }
}
