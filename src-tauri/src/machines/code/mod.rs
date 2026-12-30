//! Code that travels with a session (docs/PLAN-MACHINES.md §5.10, Phase 3a).
//!
//! The source snapshots its checkout's dirty state with git plumbing — what
//! is staged, and the working tree with untracked files and without ignored
//! ones — as two commits under `refs/mother-claude/moves/<session>/<epoch>`,
//! carried as a bundle in a move folder (without what the target already
//! has) or through hidden refs on a remote. The target lands it in its
//! checkout when that is clean or parked for this session, or in a new
//! worktree, keeps what undo needs, and proves the result file by file.
//!
//! A run on another computer (Phase 4, `work`) uses the same snapshot and
//! fetch for its work folder: a kept worktree of the target's checkout,
//! reset to each snapshot, the files git ignores kept. A task handed to
//! another computer (`task`) gets a worktree of its own at the snapshot;
//! what its session did comes back as a snapshot of that worktree and
//! becomes a branch on the asking computer, moved only forward. A team that
//! works for another gets a copy of its repository on this computer
//! (`copy`). What a role that cannot commit leaves in the folder it shares
//! is kept as a commit of ours for its review (`keep`).
//!
//! Ported from spike S2 (`spikes/machines/code/roundtrip.mjs`; findings
//! F1–F9 in `RESULTS-S2.md`). Invariants:
//! - git runs with argv only, its environment scrubbed, the repository's
//!   hooks replaced by a fresh private folder per operation (F3, F9),
//!   `GIT_OPTIONAL_LOCKS=0`, commits never signed; on Windows
//!   `core.longpaths=true`, and a path git could not read fails a snapshot
//!   (F8) — [`GitRunner`];
//! - the source's real index, HEAD, refs and files are never touched (F4):
//!   both trees come from copies of the index that keep its mtime (F1),
//!   cross-checked with `git status`;
//! - the target's checkout changes only when it is clean or parked for this
//!   session (F7), and only as far as [`undo`] can put back;
//! - a move's record comes from another machine: every id, ref, name and
//!   path in it is checked before git or the file system sees one.
//!
//! The calls block (git runs as a child process): run them off the async
//! runtime (`spawn_blocking`).

mod apply;
mod check;
mod compose;
mod copy;
mod deliver;
mod git;
mod hashed;
mod include;
mod init;
mod keep;
mod preflight;
mod repo;
mod review;
mod share;
mod snapshot;
mod start;
mod sync;
mod task;
mod types;
mod verify;
mod work;

#[cfg(test)]
mod tests;

pub use apply::{apply, remove_move_worktree, undo};
pub use check::{
    holdable_here, is_lfs_oid, is_oid, safe_name, safe_rel_path, valid_branch, valid_remote_name,
    valid_session,
};
pub use compose::{compose, Piece};
pub use copy::{folder_mark, make_copy, plan_copy, same_disk, CopyPlan, NoCopy};
pub use deliver::{
    in_commit, in_folder, read_blob, read_in_folder, take_blob, FileCheck, FileRead, FileState,
    HEAD, MAX_DELIVERABLES, READ_MAX, SINCE_GRACE_MS, TAKEN_MAX,
};
pub use git::{Git, GitOp, GitOutput, GitRunner};
pub use hashed::{hash_within, Hash, HASHED_MAX};
pub use include::{Carried, LOCAL_SETTINGS, WORKTREE_INCLUDE};
pub use init::{init_repository, FIRST_COMMIT};
pub use keep::{drop_kept_work, keep_work, uncommitted, Left, Want};
pub use preflight::{
    branch_relation, checkout_state, target_check, BranchRelation, CheckoutState, TargetCheck,
};
pub use review::{
    head_state, range_diff, DiffFile, DiffRequest, FileChange, HeadState, Only, RangeDiff,
    DEFAULT_BUDGET, DIRTY_LISTED, MAX_ASKED, MAX_BUDGET, MAX_FILES,
};
pub use share::{line_since, merge_base, share_commit, LineCommit, APPLICATION_REF};
pub use snapshot::{drop_snapshot, haves, shallow, snapshot};
pub use start::{
    bring_up, came_in, held_in, left_to_run, may_run, merge_command, move_off, new_in, verb_of,
    Bring, BringUp, MoveOff, Steps,
};
pub use sync::{
    changes, keep_and_put_back, kept_prefix, known_commits, limits_only, prune_snapshots,
    pushed_tip, read_state, root_commits, tip_of, Changes, Checkout, Kept, PutBack, PutBackError,
};
pub use task::{
    contains, drop_task_refs, held_by, land_task_branch, remove_task_tree, result_session,
    role_branch, short_branch, task_branch, task_result, task_unchanged, TaskBranchError,
    TaskLanded, TaskResult, TaskResultRequest, TaskTip, TASK_BRANCH_PREFIX,
};
pub use types::*;
pub use verify::verify;
pub use work::{
    checkouts, commit_of, end_half_done, fetch_snapshot, half_done, head_of, remove_work_tree,
    reset_work_tree, top_of, Fetched, WorkTree,
};
