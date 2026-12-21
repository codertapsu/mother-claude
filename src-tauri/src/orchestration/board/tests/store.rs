//! The boards on disk.

use super::*;

#[test]
fn the_store_writes_privately_and_reads_tolerantly() {
    let dir = tempfile::tempdir().unwrap();
    let store = BoardStore::new(Some(dir.path()));
    store
        .mutate("/work/app", |b| {
            b.create(draft("A", "frontend"), &lead(), &roles(), 1)
        })
        .unwrap();
    let file = dir
        .path()
        .join("boards")
        .join(format!("{}.json", board_key("/work/app")));
    assert!(file.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    // A newer version's status and fields read without failing.
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    v["tasks"][0]["status"] = "parked".into();
    v["tasks"][0]["sparkle"] = true.into();
    std::fs::write(&file, v.to_string()).unwrap();
    let again = BoardStore::new(Some(dir.path()));
    again.read("/work/app", |b| {
        assert_eq!(b.tasks[0].status, TaskStatus::Todo);
        assert_eq!(b.tasks[0].extra["sparkle"], true);
        assert_eq!(b.next_id, 2);
    });
    // A Windows folder is one board in any case and with either
    // separator.
    assert_eq!(board_key(r"C:\Work\App"), board_key("c:/work/app"));
    assert_ne!(board_key("/work/app"), board_key("/work/App"));
}
