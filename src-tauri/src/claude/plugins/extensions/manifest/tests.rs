use super::*;

fn manifest(v: Value) -> Manifest {
    parse(v.to_string().as_bytes()).unwrap_or_else(|e| panic!("{e}"))
}

/// One that starts `command` with `args` and `env`, and asks for `settings`.
fn made(command: &str, args: Value, env: Value, settings: Value) -> Manifest {
    manifest(json!({
        "manifest_version": "0.3", "name": "tool", "version": "1.2.0", "description": "d",
        "author": {"name": "Me"},
        "server": {"type": "node", "entry_point": "server/index.js",
            "mcp_config": {"command": command, "args": args, "env": env}},
        "user_config": settings,
    }))
}

fn folders() -> Folders {
    Folders::below(Path::new("/Users/me"))
}

fn given(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

fn started(m: &Manifest, settings: Value, system: System) -> Result<Line, String> {
    let a = answers(&m.settings, &given(settings), &BTreeSet::new())?;
    let has = |p: &str| {
        let bin = match system {
            System::Windows => "bin/tool.exe",
            _ => "bin/tool",
        };
        let there = [
            "server/index.js",
            "server/main.py",
            "server/lib",
            "mac/tool",
            "win/tool.exe",
        ];
        p == bin || there.contains(&p)
    };
    m.line(&a, &folders(), system, &has)
}

fn words(l: &Line) -> String {
    format!("{} {}", l.command, l.args.join(" "))
        .trim()
        .to_string()
}

const B: &str = BUNDLE;

#[test]
fn an_extension_becomes_a_plugin_of_claude_code() {
    let m = manifest(json!({
        "dxt_version": "0.1", "name": "@acme/files", "display_name": "Acme  Files",
        "version": "2.0.3", "description": "Reads files.\nAnd more.",
        "author": {"name": "Acme", "email": "a@acme.test"}, "homepage": "https://acme.test/files",
        "server": {"type": "node", "entry_point": "server/index.js", "mcp_config": {
            "command": "node",
            "args": ["${__dirname}/server/index.js", "${user_config.folders}"],
            "env": {"API_KEY": "${user_config.api_key}", "LOG": "${HOME}/log", "PORT": 80}}},
        "tools": [{"name": "read_file", "description": "Reads one"}, {"description": "?"}],
        "compatibility": {"platforms": ["darwin", "win32"], "runtimes": {"node": ">=18.0.0"}},
        "user_config": {
            "folders": {"type": "directory", "title": "Folders", "multiple": true, "required": true},
            "api_key": {"type": "string", "title": "API key", "sensitive": true, "required": true}}
    }));
    assert_eq!(m.title, "Acme Files");
    assert_eq!(m.tools.len(), 1);
    let a = answers(
        &m.settings,
        &given(json!({"folders": ["/a b", "/c"], "api_key": "sk-1"})),
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(a.secrets["api_key"], "sk-1");
    let line = m.line(&a, &folders(), System::Mac, &|_| true).unwrap();
    assert_eq!(line.args, [&format!("{B}/server/index.js"), "/a b", "/c"]);
    let plugin = m.plugin("files", &line, &a);
    assert_eq!(
        plugin,
        json!({
            "name": "files", "version": "2.0.3", "description": "Reads files.",
            "author": {"name": "Acme"}, "homepage": "https://acme.test/files",
            "mcpServers": {"server": {
                "command": "node",
                "args": ["${CLAUDE_PLUGIN_ROOT}/bundle/server/index.js", "/a b", "/c"],
                "env": {"API_KEY": "${user_config.api_key}", "LOG": "/Users/me/log", "PORT": "80"}}},
            "userConfig": {"api_key": {"type": "string", "title": "API key",
                "description": "API key", "sensitive": true, "required": true}}
        })
    );
    assert!(
        !plugin.to_string().contains("sk-1"),
        "the secret is not in it"
    );
    assert_eq!(not_for(&m.platforms, System::Mac), None);
    assert_eq!(
        not_for(&m.platforms, System::Linux).as_deref(),
        Some("It is made for macOS and Windows only.")
    );
}

#[test]
fn what_nobody_filled_in_is_left_out_with_its_option() {
    let m = made(
        "node",
        json!([
            "${__dirname}/server/index.js",
            "--key",
            "${user_config.key}",
            "--url=${user_config.url}",
            "--stdio",
            "${user_config.dirs}",
            "--level",
            "${user_config.level}"
        ]),
        json!({"URL": "${user_config.url}", "BOTH": "x-${user_config.url}", "ON": "${user_config.on}"}),
        json!({
            "key": {"type": "string", "title": "Key"},
            "url": {"type": "string", "title": "Address"},
            "dirs": {"type": "directory", "title": "Folders", "multiple": true},
            "level": {"type": "string", "title": "Level", "default": "info"},
            "on": {"type": "boolean", "title": "On", "default": false}
        }),
    );
    let l = started(&m, json!({"url": "  "}), System::Mac).unwrap();
    assert_eq!(
        words(&l),
        format!("node {B}/server/index.js --stdio --level info")
    );
    assert_eq!(
        l.env,
        BTreeMap::from([("BOTH".into(), "x-".into()), ("ON".into(), "false".into())])
    );
    let l = started(
        &m,
        json!({"key": "k", "url": "https://x", "dirs": ["/a", "", "/b"], "on": true}),
        System::Mac,
    )
    .unwrap();
    assert_eq!(
        words(&l),
        format!("node {B}/server/index.js --key k --url=https://x --stdio /a /b --level info")
    );
    assert_eq!(l.env["ON"], "true");
}

/// A plugin's program starts in the session's folder, not in its own.
#[test]
fn its_own_files_are_found_from_anywhere() {
    let m = made(
        "node",
        json!(["./server/index.js", "src/none.js", "../up.js", "stdio"]),
        json!({}),
        json!({}),
    );
    let l = started(&m, json!({}), System::Mac).unwrap();
    assert_eq!(
        words(&l),
        format!("node {B}/server/index.js src/none.js ../up.js stdio")
    );

    let m = made("./bin/tool", json!([]), json!({}), json!({}));
    assert_eq!(
        started(&m, json!({}), System::Mac).unwrap().command,
        format!("{B}/bin/tool")
    );
    let l = started(&m, json!({}), System::Windows).unwrap();
    assert_eq!(l.command, format!("{B}/bin/tool.exe"));

    // `uv` finds its project in the folder it is told.
    let m = made(
        "uv",
        json!(["run", "python", "-m", "tool.server"]),
        json!({}),
        json!({}),
    );
    assert_eq!(
        words(&started(&m, json!({}), System::Mac).unwrap()),
        format!("uv --directory {B} run python -m tool.server")
    );
    let m = made(
        "uv",
        json!(["run", "--directory", "${__dirname}", "server/main.py"]),
        json!({}),
        json!({}),
    );
    assert_eq!(
        words(&started(&m, json!({}), System::Mac).unwrap()),
        format!("uv run --directory {B} server/main.py")
    );
    // An option of its own program is none of uv's; told only the project, it
    // stays in the session's folder.
    let m = made(
        "uv",
        json!(["run", "server/main.py", "--project-id", "x"]),
        json!({}),
        json!({}),
    );
    assert_eq!(
        words(&started(&m, json!({}), System::Mac).unwrap()),
        format!("uv --directory {B} run server/main.py --project-id x")
    );
    let m = made(
        "uv",
        json!(["run", "--project=${__dirname}", "server/main.py"]),
        json!({}),
        json!({}),
    );
    assert_eq!(
        words(&started(&m, json!({}), System::Mac).unwrap()),
        format!("uv run --project={B} {B}/server/main.py")
    );
    let m =
        manifest(json!({"name": "t", "server": {"type": "uv", "entry_point": "server/main.py"}}));
    assert_eq!(
        words(&started(&m, json!({}), System::Mac).unwrap()),
        format!("uv --directory {B} run server/main.py")
    );
}

#[test]
fn what_it_runs_is_its_own_or_a_program_here() {
    let starts = |command: &str, settings: Value, given: Value| {
        started(
            &made(command, json!([]), json!({}), settings),
            given,
            System::Mac,
        )
    };
    for no in ["${__dirname}/../../../.ssh/id_rsa", "../tool", "bin/gone"] {
        let why = starts(no, json!({}), json!({})).unwrap_err();
        assert!(
            why.contains("its own files") || why.contains("among its files"),
            "{no}: {why}"
        );
    }
    let python = json!({"python": {"type": "string", "title": "Python"}});
    let l = starts(
        "${user_config.python}",
        python.clone(),
        json!({"python": "/opt/py/python3"}),
    );
    assert_eq!(l.unwrap().command, "/opt/py/python3");
    assert!(starts("${user_config.python}", python, json!({})).is_err());
    // A folder of its own in the environment, as the format's example has it.
    let env = json!({"DYLD_LIBRARY_PATH": "server/lib", "MODE": "a/b", "PLAIN": "server"});
    let m = made("node", json!([]), env, json!({}));
    let env = started(&m, json!({}), System::Mac).unwrap().env;
    assert_eq!(env["DYLD_LIBRARY_PATH"], format!("{B}/server/lib"));
    assert_eq!(
        (env["MODE"].as_str(), env["PLAIN"].as_str()),
        ("a/b", "server")
    );
}

#[test]
fn a_system_has_its_own_way_to_start_it() {
    let m = manifest(
        json!({"name": "t", "server": {"type": "binary", "entry_point": "x",
        "mcp_config": {"command": "${__dirname}/mac/tool", "args": ["--a"], "env": {"A": "1", "B": "1"},
            "platform_overrides": {
                "win32": {"command": "${__dirname}/win/tool.exe", "env": {"B": "2"}},
                "linux": {"args": []}}}}}),
    );
    let on = |s| started(&m, json!({}), s).unwrap();
    assert_eq!(words(&on(System::Mac)), format!("{B}/mac/tool --a"));
    assert_eq!(words(&on(System::Windows)), format!("{B}/win/tool.exe --a"));
    assert_eq!(on(System::Windows).env["A"], "1");
    assert_eq!(on(System::Windows).env["B"], "2");
    assert_eq!(words(&on(System::Linux)), format!("{B}/mac/tool"));
    // Only for one system.
    let m = manifest(
        json!({"name": "t", "server": {"type": "binary", "mcp_config": {
        "platform_overrides": {"win32": {"command": "cmd"}}}}}),
    );
    let why = started(&m, json!({}), System::Mac).unwrap_err();
    assert!(why.contains("on macOS"), "{why}");
}

#[test]
fn windows_runs_npms_scripts_through_its_command_prompt_or_not_at_all() {
    let m = made(
        "npx",
        json!(["-y", "tool@latest", "${user_config.q}"]),
        json!({"Q": "${user_config.q}"}),
        json!({"q": {"type": "string", "title": "Q"}}),
    );
    let l = started(&m, json!({"q": "a b"}), System::Windows).unwrap();
    assert_eq!(
        (l.command.as_str(), l.args.join("|").as_str()),
        ("cmd", "/c|npx|-y|tool@latest|a b")
    );
    for no in ["a & calc", "%PATH%", "a\"b", "a|b", "a^b"] {
        let why = started(&m, json!({ "q": no }), System::Windows).unwrap_err();
        assert!(why.contains("npx safely"), "{no}: {why}");
        // Nobody reads it as more than a text elsewhere.
        assert!(started(&m, json!({ "q": no }), System::Mac).is_ok());
    }
    // A secret is filled in by Claude Code: it is held to the same, and its
    // value is in no answer.
    let secret = json!({"key": {"type": "string", "title": "API key", "sensitive": true}});
    let m = made(
        "npx",
        json!(["tool", "--key", "${user_config.key}"]),
        json!({}),
        secret.clone(),
    );
    let why = started(&m, json!({"key": "p&calc"}), System::Windows).unwrap_err();
    assert!(
        why.starts_with("API key:") && !why.contains("calc"),
        "{why}"
    );
    assert!(started(&m, json!({"key": "plain-1"}), System::Windows).is_ok());
    // In the environment it passes no command prompt.
    let m = made(
        "npx",
        json!(["tool"]),
        json!({"KEY": "${user_config.key}"}),
        secret,
    );
    assert!(started(&m, json!({"key": "p&calc"}), System::Windows).is_ok());
}

#[test]
fn a_name_only_the_claude_app_knows_is_said() {
    let m = made("node", json!(["${SECRET_STORE}/x"]), json!({}), json!({}));
    let why = started(&m, json!({}), System::Mac).unwrap_err();
    assert_eq!(
        why,
        "It uses ${SECRET_STORE}, which only the Claude app knows."
    );
    let m = made("node", json!(["${user_config.gone}"]), json!({}), json!({}));
    assert!(started(&m, json!({}), System::Mac)
        .unwrap_err()
        .contains("(gone)"));
    let m = made(
        "node",
        json!(["a${b", "${/}x${pathSeparator}", "${DOWNLOADS}"]),
        json!({}),
        json!({}),
    );
    let l = started(&m, json!({}), System::Mac).unwrap();
    assert_eq!(l.args, ["a${b", "/x/", &folders().downloads]);
    assert_eq!(
        started(&m, json!({}), System::Windows).unwrap().args[1],
        "\\x\\"
    );
}

#[test]
fn a_setting_is_checked_as_it_is_given() {
    let m = made(
        "node",
        json!([]),
        json!({}),
        json!({
            "n": {"type": "number", "title": "Port", "min": 1, "max": 65535},
            "s": {"type": "boolean", "title": "On"},
            "t": {"type": "string", "title": "Name", "required": true}
        }),
    );
    let check = |v: Value| answers(&m.settings, &given(v), &BTreeSet::new());
    assert!(check(json!({"t": "x", "n": 80, "s": true})).is_ok());
    // A switch nobody touched is off, as it looks.
    let switch = json!({"s": {"type": "boolean", "title": "On", "required": true}});
    let m2 = made("node", json!([]), json!({}), switch);
    let a = answers(&m2.settings, &Map::new(), &BTreeSet::new()).unwrap();
    assert_eq!(a.plain["s"], Given::One("false".into()));
    for (v, why) in [
        (json!({}), "Name is missing."),
        (json!({"t": "  "}), "Name is missing."),
        (json!({"t": "a\nb"}), "Name: one line"),
        (json!({"t": "${HOME}"}), "Name: ${"),
        (json!({"t": {"a": 1}}), "Name: this is not"),
        (json!({"t": "x", "n": "many"}), "Port: a number"),
        (json!({"t": "x", "n": 0}), "Port: from 1 to 65535."),
        (json!({"t": "x", "s": "maybe"}), "On: on or off"),
    ] {
        let said = check(v.clone()).unwrap_err();
        assert!(said.starts_with(why), "{v}: {said}");
    }
}

#[test]
fn a_secret_is_one_by_its_name_too_and_stays_where_it_is() {
    let m = made(
        "node",
        json!([
            "--secret",
            "${user_config.api-secret}",
            "--id",
            "${user_config.id}"
        ]),
        json!({"TOKEN": "${user_config.TOKEN}"}),
        json!({
            "api-secret": {"type": "string", "title": "Secret", "required": true},
            "TOKEN": {"type": "string", "title": "Token", "sensitive": true, "default": "demo"},
            "id": {"type": "string", "title": "Client ID"},
            "remember_token": {"type": "boolean", "title": "Remember"}
        }),
    );
    let secret: Vec<&str> = m
        .settings
        .iter()
        .filter(|s| s.secret)
        .map(|s| s.key.as_str())
        .collect();
    assert_eq!(secret, ["TOKEN", "api-secret"]);
    // Given before: not asked again; the other one has a default everybody has.
    let had = BTreeSet::from(["api-secret".to_string()]);
    assert!(answers(&m.settings, &Map::new(), &BTreeSet::new()).is_err());
    let a = answers(&m.settings, &Map::new(), &had).unwrap();
    assert!(a.secrets.is_empty());
    let l = m.line(&a, &folders(), System::Mac, &|_| false).unwrap();
    assert_eq!(words(&l), "node --secret ${user_config.api_secret}");
    assert_eq!(l.env["TOKEN"], "demo");
    let p = m.plugin("t", &l, &a);
    let options = p["userConfig"].as_object().unwrap();
    assert_eq!(options.keys().collect::<Vec<_>>(), ["api_secret"]);
    // Its default is there for an account that gave none.
    let all = BTreeSet::from(["api-secret".to_string(), "TOKEN".to_string()]);
    let a = answers(&m.settings, &Map::new(), &all).unwrap();
    let l = m.line(&a, &folders(), System::Mac, &|_| false).unwrap();
    assert_eq!(l.env["TOKEN"], "${user_config.TOKEN}");
    let p = m.plugin("t", &l, &a);
    assert_eq!(p["userConfig"]["TOKEN"]["default"], "demo");
    // A number may be one; a list of them has no place.
    let pin = |kind: &str, more: Value| {
        let mut s = json!({"type": kind, "title": "PIN", "sensitive": true});
        s.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let v = json!({"name": "t", "server": {"mcp_config": {"command": "node"}},
            "user_config": {"pin": s}});
        parse(v.to_string().as_bytes())
    };
    assert!(pin("number", json!({})).unwrap().settings[0].secret);
    assert!(pin("string", json!({"multiple": true})).is_err());
    // Two of one name for Claude Code.
    let twice = json!({"name": "t", "server": {"mcp_config": {"command": "node"}}, "user_config": {
        "a-token": {"type": "string"}, "a_token": {"type": "string"}}});
    assert!(parse(twice.to_string().as_bytes()).is_err());
}

#[test]
fn what_is_no_manifest_says_why() {
    for (v, why) in [
        (json!({"server": {}}), "names no extension"),
        (json!({"name": "x"}), "names no program"),
        (
            json!({"name": "x", "server": {"type": "node"}}),
            "how to start it",
        ),
        (
            json!({"name": "x", "server": {"mcp_config": {"command": "a", "args": [{}]}}}),
            "a way this app knows",
        ),
        (
            json!({"name": "x", "server": {"mcp_config": {"command": "a", "env": {"A B": "1"}}}}),
            "a way this app knows",
        ),
    ] {
        let said = parse(v.to_string().as_bytes()).unwrap_err();
        assert!(said.contains(why), "{v}: {said}");
    }
    assert!(parse(b"nope").is_err());
    let with_mark = format!(
        "\u{feff}{}",
        json!({"name": "x", "server": {"mcp_config": {"command": "a"}}})
    );
    assert_eq!(parse(with_mark.as_bytes()).unwrap().title, "x");
}

#[test]
fn the_program_it_needs_is_known_by_name() {
    let needs = |c: &str| {
        made(c, json!([]), json!({}), json!({}))
            .needs(System::Mac)
            .map(|n| n.0)
    };
    assert_eq!(needs("npx").as_deref(), Some("node"));
    assert_eq!(needs("python3").as_deref(), Some("python"));
    assert_eq!(needs("uvx").as_deref(), Some("uv"));
    assert_eq!(needs("docker").as_deref(), Some("docker"));
    assert_eq!(needs("${__dirname}/tool"), None, "it brings its own");
    assert_eq!(
        needs("${user_config.python}"),
        None,
        "the person says which"
    );
    for (has, wants, enough) in [
        ("24.18.0", ">=20.0.0", true),
        ("24.18.0", ">=24", true),
        ("18.20.1", ">=20", false),
        ("3.9.6", ">=3.11,<3.16", false),
        ("3.14", ">=3.11,<3.16", true),
        ("22.3", "^22", true),
        ("", ">=20", true),
    ] {
        assert_eq!(is_enough(has, wants), enough, "{has} for {wants}");
    }
}

#[test]
fn versions_are_told_apart_as_people_do() {
    for (later, than) in [
        ("1.0.1", "1.0.0"),
        ("v1.1306.2", "v1.1305.9"),
        ("1.10.0", "1.9"),
        ("2.0.0", "2.0.0-beta.1"),
        ("2.0.0-beta.10", "2.0.0-beta.2"),
        ("2.0.0-rc.1", "2.0.0-beta.9"),
    ] {
        assert!(is_later(later, than), "{later} > {than}");
        assert!(!is_later(than, later), "{than} < {later}");
    }
    for (a, b) in [
        ("1.0", "1.0.0"),
        ("1.0.0+a", "1.0.0+b"),
        ("nightly", "1.0"),
        ("", ""),
    ] {
        assert!(!is_later(a, b) && !is_later(b, a), "{a} {b}");
    }
    assert!(is_trial("4.0.0-beta.14") && !is_trial("4.0.0") && !is_trial("nightly"));
}

#[test]
fn it_says_what_will_run() {
    let m = made(
        "npx",
        json!([
            "-y",
            "tool",
            "${__dirname}/a.json",
            "--key",
            "${user_config.key}"
        ]),
        json!({}),
        json!({"key": {"type": "string", "title": "API key"}}),
    );
    assert_eq!(
        m.started_as(System::Mac),
        "npx -y tool a.json --key <API key>"
    );
    assert!(m.downloads(System::Mac));
    let m = made(
        "node",
        json!(["${__dirname}/server/index.js"]),
        json!({}),
        json!({}),
    );
    assert_eq!(m.started_as(System::Mac), "node server/index.js");
    assert!(!m.downloads(System::Mac));
}

#[test]
fn a_version_can_name_a_folder() {
    for (v, plain) in [
        ("1.0.1", "1.0.1"),
        ("2.0.0-beta.1+x", "2.0.0-beta.1+x"),
        ("../../x", "x"),
        ("", "1.0.0"),
        ("v 1/2", "v12"),
    ] {
        assert_eq!(plugin_version(v), plain, "{v}");
    }
}

/// Every bundle in the folder `MC_BUNDLES` names (`<any>/file.mcpb`), as
/// downloaded from GitHub: unpacked, read and turned into a line on every
/// system. By hand: nothing of them runs.
#[test]
#[ignore = "reads real bundles from the folder MC_BUNDLES names"]
fn real_bundles_are_understood() {
    let from = std::path::PathBuf::from(std::env::var("MC_BUNDLES").unwrap());
    let to = tempfile::tempdir().unwrap();
    let mut n = 0;
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let out = to.path().join(&name);
        super::super::files::unpack(&e.path().join("file.mcpb"), &out)
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        let m = super::super::files::manifest(&out).unwrap_or_else(|why| panic!("{name}: {why}"));
        let mut given = Map::new();
        for s in &m.settings {
            let v = match s.kind {
                SettingKind::Number => json!(s.min.unwrap_or(1.0)),
                SettingKind::Switch => json!(true),
                SettingKind::Text if s.multiple => json!(["a"]),
                _ => json!("/x"),
            };
            if s.required {
                given.insert(s.key.clone(), v);
            }
        }
        for system in [System::Mac, System::Windows, System::Linux] {
            let a = answers(&m.settings, &given, &BTreeSet::new())
                .unwrap_or_else(|why| panic!("{name}: {why}"));
            let has = |p: &str| out.join(p).exists();
            let line = m.line(&a, &folders(), system, &has);
            let line = line.unwrap_or_else(|why| panic!("{name} on {system:?}: {why}"));
            if system == System::here() {
                println!("{name}: {} | {}", words(&line), m.started_as(system));
            }
        }
        std::fs::remove_dir_all(&out).unwrap();
        n += 1;
    }
    assert!(n > 0);
}
