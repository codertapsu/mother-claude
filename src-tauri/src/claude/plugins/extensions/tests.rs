use super::super::directory::tests as entries;
use super::*;

fn place() -> (tempfile::TempDir, Place) {
    let dir = tempfile::tempdir().unwrap();
    let place = Place(dir.path().join("extensions"));
    (dir, place)
}

fn record(name: &str, entry: Option<&str>) -> Record {
    Record {
        name: name.into(),
        called: name.into(),
        title: name.to_uppercase(),
        version: "1.0.0".into(),
        entry: entry.map(str::to_string),
        ..Record::default()
    }
}

fn manifest(v: Value) -> Manifest {
    manifest::parse(v.to_string().as_bytes()).unwrap()
}

fn listed(records: &[Record]) -> List {
    List {
        records: records.to_vec(),
        odd: Vec::new(),
    }
}

#[test]
fn the_marketplace_names_what_is_kept() {
    let (_dir, place) = place();
    assert_eq!(place.records(), []);
    let all = [record("a", None), record("b", Some("ant.dir.x"))];
    place.keep(&listed(&all)).unwrap();
    assert_eq!(place.records(), all);
    let market = place.0.join(".claude-plugin/marketplace.json");
    let market: Value = persist::read_json(&market).unwrap();
    assert_eq!(market["name"], MARKETPLACE);
    assert_eq!(market["plugins"][1]["source"], "./plugins/b");
}

/// Entries a later version wrote stay as they are, whatever is changed here.
#[test]
fn what_cannot_be_read_is_kept_and_costs_no_files() {
    let (_dir, place) = place();
    let later = json!({"name": "c", "from": "theMoon"});
    let v = json!({"extensions": [7, {"name": "../x"}, record("a", None), later]});
    persist::write_json_private(&place.list(), &v).unwrap();
    std::fs::create_dir_all(place.bundle("c")).unwrap();
    place.tidy("old_1");
    assert!(place.bundle("c").exists());
    let list = place.known().unwrap();
    assert_eq!((list.records.len(), list.odd.len()), (1, 3));
    place
        .keep(&list.with(record("b", None)).without("a"))
        .unwrap();
    let v: Value = persist::read_json(&place.list()).unwrap();
    assert_eq!(v["extensions"][0]["name"], "b");
    assert!(v["extensions"].as_array().unwrap().contains(&later));
}

/// A list that cannot be read names nothing: nothing may go for that, and
/// nothing may be written over it.
#[test]
fn a_broken_list_costs_no_files() {
    let (_dir, place) = place();
    std::fs::create_dir_all(place.bundle("a")).unwrap();
    place.tidy("old_1");
    assert!(place.bundle("a").exists(), "no list at all");
    std::fs::write(place.list(), "{ half").unwrap();
    assert!(place.known().unwrap_err().contains("Nothing was changed"));
    assert_eq!(place.records(), []);
    place.tidy("old_2");
    assert!(place.bundle("a").exists());
    std::fs::write(place.list(), r#"{"extensions": 7}"#).unwrap();
    assert!(place.known().is_err());
}

fn gone(path: &Path) -> bool {
    for _ in 0..150 {
        if !path.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

#[test]
fn what_an_earlier_run_left_is_cleared_away() {
    let (_dir, place) = place();
    place.keep(&listed(&[record("a", None)])).unwrap();
    for d in [
        place.bundle("a"),
        place.bundle("gone"),
        place.reading().join("rd_1"),
        place.0.join("old_0/x"),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    place.tidy("old_1");
    assert!(place.bundle("a").exists());
    for g in [place.plugin("gone"), place.reading(), place.0.join("old_0")] {
        assert!(!g.exists(), "{g:?}");
    }
    assert!(
        gone(&place.0.join("old_1")),
        "moved aside, and deleted behind that"
    );
}

/// A session holds the new version's files, so the older one could not be put
/// back: it goes on waiting, whatever is tried meanwhile, and comes back once
/// it can.
#[cfg(unix)]
#[test]
fn a_version_that_could_not_be_put_back_goes_on_waiting() {
    use std::os::unix::fs::PermissionsExt as _;
    let (_dir, place) = place();
    place.keep(&listed(&[record("a", None)])).unwrap();
    std::fs::create_dir_all(place.before("a").join(".claude-plugin")).unwrap();
    std::fs::write(place.before("a").join(".claude-plugin/plugin.json"), "{}").unwrap();
    // (A file that cannot be deleted, as one in use on Windows.)
    let held = place.bundle("a");
    std::fs::create_dir_all(&held).unwrap();
    std::fs::write(held.join("in-use"), "").unwrap();
    let may =
        |mode: u32| std::fs::set_permissions(&held, std::fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    assert!(place.put_back("a").unwrap_err().contains("in use"));
    place.tidy("old_1");
    assert!(place
        .before("a")
        .join(".claude-plugin/plugin.json")
        .exists());
    may(0o755);
    place.put_back("a").unwrap();
    assert!(place.plugin_json("a").is_file() && !place.before("a").exists());
    // One that is whole stays, whatever waits beside it.
    std::fs::create_dir_all(place.before("a")).unwrap();
    place.put_back("a").unwrap();
    assert!(place.plugin_json("a").is_file());
}

/// The app ended in the middle of an update: the version before is there
/// again. One that was finished stays.
#[test]
fn an_update_cut_short_is_undone_at_the_next_start() {
    let (_dir, place) = place();
    place
        .keep(&listed(&[record("half", None), record("done", None)]))
        .unwrap();
    let write = |at: PathBuf, text: &str| {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    };
    for name in ["half", "done"] {
        write(place.before(name).join("bundle/v"), "old");
        write(place.before(name).join(".claude-plugin/plugin.json"), "{}");
        write(place.bundle(name).join("v"), "new");
    }
    write(place.plugin_json("done"), "{}");
    place.tidy("old_1");
    let version = |name: &str| std::fs::read_to_string(place.bundle(name).join("v")).unwrap();
    assert_eq!(
        (version("half").as_str(), version("done").as_str()),
        ("old", "new")
    );
    assert!(place.plugin_json("half").is_file());
    assert!(!place.before("half").exists() && !place.before("done").exists());
}

#[test]
fn an_update_is_the_same_extension_and_a_namesake_is_not() {
    let by = |entry: Option<&str>, publisher: Option<&str>| Record {
        publisher: publisher.map(str::to_string),
        ..record("files", entry)
    };
    assert!(by(Some("x"), None).is(Some("x"), "renamed", None));
    assert!(!by(Some("x"), None).is(Some("y"), "files", None));
    // Added from a file: by its name and who made it.
    assert!(by(None, Some("Me")).is(Some("x"), "files", Some("Me")));
    assert!(!by(None, Some("Me")).is(None, "files", Some("Someone")));

    let m =
        |name: &str| manifest(json!({"name": name, "server": {"mcp_config": {"command": "a"}}}));
    let mut list = listed(&[record("files", None)]);
    list.odd.push(json!({"name": "later"}));
    for (own, name) in [
        ("@acme/Files", "files-2"),
        ("Revolut X", "revolut-x"),
        ("日本", "extension"),
        ("later", "later-2"),
        // Names of our own plugins, of our routes, and of Windows' devices.
        ("mother-claude", "mother-claude-2"),
        ("session", "session-2"),
        ("read", "read-2"),
        ("nul", "nul-2"),
    ] {
        assert_eq!(new_name(&m(own), &list), name, "{own}");
    }
}

#[test]
fn a_later_version_in_the_directory_shows() {
    let known = [entries::entry(entries::blender())];
    let id = "ant.dir.gh.blender.blender-mcp";
    let plugin = format!("blender-mcp@{MARKETPLACE}");
    let of = |version: &str| {
        let r = Record {
            version: version.into(),
            ..record("blender-mcp", Some(id))
        };
        about(&[r], &known, &plugin).unwrap().newer
    };
    assert_eq!(of("1.0.0").as_deref(), Some("1.0.1"));
    assert_eq!(of("1.0.1"), None);
    assert_eq!(of("1.2"), None, "newer than the directory's");
    // Its release is called 1.0.1, its manifest still says 1.0.0.
    let r = Record {
        release: Some("1.0.1".into()),
        ..record("blender-mcp", Some(id))
    };
    assert_eq!(about(&[r], &known, &plugin).unwrap().newer, None);
    assert_eq!(about(&[record("x", None)], &known, "x@other"), None);
}

#[test]
fn python_is_called_what_it_is_called_here() {
    let only = |name: &'static str| move |p: &str| p == name;
    assert_eq!(as_it_is_called("python3", &only("python")), "python");
    assert_eq!(as_it_is_called("python", &only("python3")), "python3");
    assert_eq!(as_it_is_called("python", &|_| true), "python");
    assert_eq!(as_it_is_called("python3", &|_| false), "python3");
    assert_eq!(as_it_is_called("node", &only("python")), "node");
}

#[test]
fn a_change_keeps_what_other_accounts_gave() {
    let m = || {
        manifest(
            json!({"name": "t", "server": {"mcp_config": {"command": "node",
            "env": {"K": "${user_config.api_key}", "U": "${user_config.url}"}}},
            "user_config": {
                "api_key": {"type": "string", "title": "Key", "sensitive": true},
                "url": {"type": "string", "title": "Address"}}}),
        )
    };
    let given = |v: Value| v.as_object().unwrap().clone();
    let first = plan(
        m(),
        "t".into(),
        None,
        &given(json!({"api_key": "s3cret", "url": "https://a", "other": 1})),
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(first.record.settings, given(json!({"url": "https://a"})));
    assert_eq!(
        first.record.secrets,
        BTreeSet::from(["api_key".to_string()])
    );
    let kept = serde_json::to_string(&first.record).unwrap();
    assert!(!kept.contains("s3cret"), "{kept}");
    // Another account, without that secret: the file still names it.
    let second = plan(
        m(),
        "t".into(),
        Some(&first.record),
        &Map::new(),
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(second.answers.kept.contains("api_key"));
    assert!(second.answers.secrets.is_empty());
    assert_eq!(second.record.settings, Map::new());
}

#[test]
fn a_project_everybody_shares_cannot_have_one() {
    assert!(check_scope(Scope::Project).is_err());
    assert!(check_scope(Scope::User).is_ok() && check_scope(Scope::Local).is_ok());
}

#[test]
fn an_update_goes_where_it_is_and_a_new_one_where_it_was_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().to_string_lossy().into_owned();
    let v = json!([
        {"id": "t@mother-claude-extensions", "scope": "user"},
        {"id": "t@mother-claude-extensions", "scope": "local", "projectPath": project},
        {"id": "t@mother-claude-extensions", "scope": "local", "projectPath": "/gone/project"},
        {"id": "other@mother-claude-extensions", "scope": "user"}
    ]);
    let there = super::super::parse_installed(&v);
    let t = "t@mother-claude-extensions";
    let of = |asked| -> Vec<(Scope, bool)> {
        let all = spots(t, &there, asked).unwrap().into_iter();
        all.map(|s| (s.scope, s.new)).collect()
    };
    let mut both = of(None);
    both.sort_by_key(|(s, _)| s.as_str());
    assert_eq!(both, [(Scope::Local, false), (Scope::User, false)]);
    assert_eq!(of(Some((Scope::User, None))), [(Scope::User, false)]);
    let here = Some(dir.path().to_path_buf());
    assert_eq!(of(Some((Scope::Local, here))), [(Scope::Local, false)]);
    let other = tempfile::tempdir().unwrap();
    let elsewhere = Some(other.path().to_path_buf());
    assert_eq!(of(Some((Scope::Local, elsewhere))), [(Scope::Local, true)]);
    let new = spots("new@mother-claude-extensions", &there, None).unwrap();
    assert_eq!(
        (new.len(), new[0].scope, new[0].new),
        (1, Scope::User, true)
    );
}

/// Its disk is not connected now: an update must not make it one for every
/// session.
#[test]
fn one_whose_project_is_away_is_not_turned_on_everywhere() {
    let v = json!([{"id": "t@mother-claude-extensions", "scope": "local", "projectPath": "/gone/site"}]);
    let there = super::super::parse_installed(&v);
    let why = spots("t@mother-claude-extensions", &there, None).unwrap_err();
    assert!(why.contains("/gone/site"), "{why}");
}

#[test]
fn one_of_a_project_is_asked_for_in_its_folder() {
    let at = |scope: Scope, project: Option<&str>| Spot {
        scope,
        project: project.map(PathBuf::from),
        new: false,
    };
    let (user, a) = (at(Scope::User, None), at(Scope::Local, Some("/a")));
    let both = [a, user];
    assert_eq!(folder_of(&both[..1]), Some(Path::new("/a")));
    assert_eq!(folder_of(&both), None, "known everywhere");
    assert_eq!(folder_of(&[]), None);
}
