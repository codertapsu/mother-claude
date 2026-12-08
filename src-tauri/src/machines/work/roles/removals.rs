//! Roles this computer's teams removed while the computer that ran them
//! could not be told (docs/TEAMS.md "A role on another computer").
//!
//! Removing a team takes its roles away on the computers that ran them, one
//! `DELETE` each. A computer that is asleep or off at that moment, or has
//! Computers off, keeps the role — its record, its worktree, and for a role
//! in place its folder *in a team* — and nobody is left to ask again: the
//! team is gone here. So a removal that was not delivered is kept
//! (`<app data>/machines/work/roles/removals.json`, 0600, atomic, read entry
//! by entry) and asked again by the launcher's loop, until that computer
//! took the role away or no longer knows it, for 30 days.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

/// The list's file, beside the bindings' own folders (a name that is no
/// binding's is never read as one).
const FILE: &str = "removals.json";
/// How long a removal is asked for.
pub const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// How long between two tries.
pub const RETRY_MS: i64 = 60 * 1000;
/// The most kept (the oldest go first).
const MAX: usize = 500;

/// One role to take away on another computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    /// The computer that ran the role, and the role's binding there.
    pub machine: String,
    pub binding: String,
    /// The team and the role it was (for the audit line).
    #[serde(default)]
    pub team: String,
    #[serde(default)]
    pub role: String,
    /// When it was removed here, and when that computer was last asked.
    pub at: i64,
    #[serde(default)]
    pub tried_at: i64,
}

impl Removal {
    /// Ids from a file go into a request's path: only ones shaped as ours.
    fn valid(&self) -> bool {
        super::is_binding_id(&self.binding) && crate::machines::ids::is_machine_id(&self.machine)
    }
}

/// The removals still to deliver (`Roles::removals`).
pub struct Removals {
    file: Option<PathBuf>,
    list: Mutex<Vec<Removal>>,
}

impl Removals {
    /// The list kept under `roles_dir` (none without a data folder).
    pub fn load(roles_dir: Option<&Path>) -> Self {
        let file = roles_dir.map(|d| d.join(FILE));
        let list = file.as_deref().map(read).unwrap_or_default();
        Self {
            file,
            list: Mutex::new(list),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Removal>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, list: &[Removal]) {
        let Some(file) = &self.file else {
            return;
        };
        if let Some(dir) = file.parent() {
            if std::fs::create_dir_all(dir).is_ok() {
                crate::claude::transfer::private_dir(dir);
            }
        }
        if let Err(e) = crate::persist::write_json_private(file, &list) {
            tracing::warn!(error = %e, "the roles still to remove elsewhere could not be saved");
        }
    }

    /// Keep `r` to ask again (a binding is kept once; the oldest go when
    /// there are too many).
    pub fn add(&self, r: Removal) {
        if !r.valid() {
            return;
        }
        let mut list = self.lock();
        if list.iter().any(|x| x.binding == r.binding) {
            return;
        }
        list.push(r);
        if list.len() > MAX {
            let excess = list.len() - MAX;
            list.drain(..excess);
        }
        self.save(&list);
    }

    /// The removals to ask for at `now` — each marked as asked, so the next
    /// look leaves it alone for [`RETRY_MS`]. What waited longer than
    /// [`KEEP_MS`] is dropped.
    pub fn due(&self, now: i64) -> Vec<Removal> {
        let mut list = self.lock();
        let before = list.len();
        list.retain(|r| now - r.at < KEEP_MS);
        let mut out = Vec::new();
        for r in list.iter_mut() {
            if now - r.tried_at >= RETRY_MS {
                r.tried_at = now;
                out.push(r.clone());
            }
        }
        if !out.is_empty() || list.len() != before {
            self.save(&list);
        }
        out
    }

    /// That computer took the role away (or never knew it).
    pub fn done(&self, binding: &str) {
        let mut list = self.lock();
        let before = list.len();
        list.retain(|r| r.binding != binding);
        if list.len() != before {
            self.save(&list);
        }
    }

    pub fn all(&self) -> Vec<Removal> {
        self.lock().clone()
    }
}

/// The file's entries, one at a time: one that does not parse, or whose ids
/// are not shaped as ours, is skipped.
fn read(file: &Path) -> Vec<Removal> {
    let entries: Vec<serde_json::Value> = crate::persist::read_json(file).unwrap_or_default();
    entries
        .into_iter()
        .filter_map(|e| serde_json::from_value::<Removal>(e).ok())
        .filter(Removal::valid)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MACHINE: &str = "0123456789abcdef0123456789abcdef";

    fn removal(binding: &str, at: i64) -> Removal {
        Removal {
            machine: MACHINE.into(),
            binding: binding.into(),
            team: "tm_0123456789ab".into(),
            role: "windows".into(),
            at,
            tried_at: at,
        }
    }

    #[test]
    fn a_removal_is_kept_asked_again_and_dropped_when_done_or_old() {
        assert!(removal("rb_0123456789abcdef", 0).valid(), "the test's ids");
        let dir = tempfile::tempdir().unwrap();
        let roles = dir.path().join("roles");
        let kept = Removals::load(Some(&roles));
        assert!(kept.all().is_empty());
        kept.add(removal("rb_0123456789abcdef", 1_000));
        kept.add(removal("rb_0123456789abcdef", 2_000));
        kept.add(removal("rb_fedcba9876543210", 5_000));
        assert_eq!(kept.all().len(), 2, "a binding is kept once");
        // Ids that are not ours are never kept (they go into a path).
        kept.add(removal("../../etc", 1_000));
        let mut odd = removal("rb_00000000000000aa", 1_000);
        odd.machine = "../x".into();
        kept.add(odd);
        assert_eq!(kept.all().len(), 2);

        // Asked a minute after the last try, and then left alone for one.
        assert!(kept.due(1_000 + RETRY_MS - 1).is_empty());
        let due = kept.due(1_000 + RETRY_MS);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].binding, "rb_0123456789abcdef");
        assert!(kept.due(1_000 + RETRY_MS + 1).is_empty());
        let due = kept.due(5_000 + RETRY_MS);
        assert_eq!(due.len(), 1, "the other one's turn: {due:?}");
        assert_eq!(due[0].binding, "rb_fedcba9876543210");

        // It survives a restart, entry by entry.
        let file = roles.join(FILE);
        let mut on_disk: Vec<serde_json::Value> = crate::persist::read_json(&file).unwrap();
        assert_eq!(on_disk.len(), 2);
        on_disk.push(serde_json::json!({ "binding": 7 }));
        on_disk.push(serde_json::json!({ "machine": MACHINE, "binding": "rb_x", "at": 1 }));
        crate::persist::write_json_private(&file, &on_disk).unwrap();
        let again = Removals::load(Some(&roles));
        assert_eq!(again.all(), kept.all(), "what does not parse is skipped");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Done: gone, here and on disk. Too old: dropped unasked.
        again.done("rb_0123456789abcdef");
        assert_eq!(again.all().len(), 1);
        assert_eq!(Removals::load(Some(&roles)).all().len(), 1);
        assert!(again.due(5_000 + KEEP_MS).is_empty());
        assert!(again.all().is_empty());
        assert!(Removals::load(Some(&roles)).all().is_empty());

        // Without a data folder nothing is written, and nothing breaks.
        let nowhere = Removals::load(None);
        nowhere.add(removal("rb_0123456789abcdef", 1));
        assert_eq!(nowhere.all().len(), 1);
    }
}
