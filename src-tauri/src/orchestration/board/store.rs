//! The boards on disk: one file per project, cached in memory.

use super::*;

/// The boards, one per project, cached in memory and written on every
/// change.
#[derive(Debug, Default)]
pub struct BoardStore {
    dir: Option<PathBuf>,
    boards: Mutex<HashMap<String, Board>>,
}

/// The file name of a project's board: a hash of the folder as Claude Code
/// compares it (a Windows folder in any case, with either separator).
pub fn board_key(project: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(crate::claude::paths::path_key(project).as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

impl BoardStore {
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            dir: data_dir.map(|d| d.join("boards")),
            boards: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Board>> {
        self.boards.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(format!("{key}.json")))
    }

    fn load<'a>(&self, map: &'a mut HashMap<String, Board>, project: &str) -> &'a mut Board {
        let key = board_key(project);
        map.entry(key.clone()).or_insert_with(|| {
            self.path(&key)
                .and_then(|p| crate::persist::read_json::<Board>(&p))
                .filter(|b| crate::claude::paths::same_path(&b.project, project))
                .unwrap_or_else(|| Board::new(project))
        })
    }

    /// Read a project's board.
    pub fn read<R>(&self, project: &str, f: impl FnOnce(&Board) -> R) -> R {
        let mut map = self.lock();
        f(self.load(&mut map, project))
    }

    /// Change a project's board; written when `f` succeeds, and left as it
    /// was when it does not, however far `f` came. A failed write is logged
    /// (the change stays in memory and goes out with the next).
    pub fn mutate<R, E>(
        &self,
        project: &str,
        f: impl FnOnce(&mut Board) -> Result<R, E>,
    ) -> Result<R, E> {
        let mut map = self.lock();
        let board = self.load(&mut map, project);
        let out = whole(board, f)?;
        self.save(project, board);
        Ok(out)
    }

    /// [`Self::mutate`] for a change that may set or clear other tasks'
    /// waits (a goal's plan approved, or put back to planning): the board is
    /// settled in the same write ([`Board::settle`]), and the tasks that
    /// changed come back with `f`'s answer, for `delegation::on_change`.
    pub fn mutate_settled<R, E>(
        &self,
        project: &str,
        f: impl FnOnce(&mut Board) -> Result<R, E>,
    ) -> Result<(R, Vec<Change>), E> {
        let mut map = self.lock();
        let board = self.load(&mut map, project);
        let out = whole(board, f)?;
        let settled = board.settle(crate::claude::registry::now_ms());
        self.save(project, board);
        Ok((out, settled))
    }

    /// Settle a project's board ([`Board::settle`]: the loop does, every
    /// pass), written only when a wait changed: the tasks that did.
    pub fn settle(&self, project: &str) -> Vec<Change> {
        let mut map = self.lock();
        let board = self.load(&mut map, project);
        let settled = board.settle(crate::claude::registry::now_ms());
        if !settled.is_empty() {
            self.save(project, board);
        }
        settled
    }

    fn save(&self, project: &str, board: &Board) {
        if let Some(path) = self.path(&board_key(project)) {
            if let Err(e) = crate::persist::write_json_private(&path, board) {
                tracing::warn!(error = %e, "could not save the task board");
            }
        }
    }
}

/// `f`'s change to `board`, whole or not at all.
fn whole<R, E>(board: &mut Board, f: impl FnOnce(&mut Board) -> Result<R, E>) -> Result<R, E> {
    let before = board.clone();
    let out = f(board);
    if out.is_err() {
        *board = before;
    }
    out
}
