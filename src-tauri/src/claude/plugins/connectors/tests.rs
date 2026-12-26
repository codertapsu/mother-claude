use super::super::directory::tests as entries;
use super::*;

fn write(path: &Path, v: Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, v.to_string()).unwrap();
}

#[test]
fn what_is_configured_is_read_without_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("site");
    std::fs::create_dir_all(&project).unwrap();
    let home = ClaudeHome::for_account_dir(dir.path().join("account"));
    let mut projects = serde_json::Map::new();
    projects.insert(
        project.to_string_lossy().into_owned(),
        json!({"mcpServers": {"mine": {"type": "http", "url": "https://mcp.notion.com/s3cret/mcp"}}}),
    );
    projects.insert(
        "/elsewhere".into(),
        json!({"mcpServers": {"theirs": {"url": "https://x.example.com"}}}),
    );
    write(
        &home.claude_json(),
        json!({
            "mcpServers": {
                "slack": {"type": "http", "url": "https://mcp.slack.com/mcp/",
                          "headers": {"Authorization": "Bearer t0ken"}},
                "local": {"command": "node", "args": ["x.js"]},
                "broken": 7
            },
            "projects": projects
        }),
    );
    write(
        &project.join(".mcp.json"),
        json!({"mcpServers": {"dd": {"type": "http", "url": "https://mcp.us3.datadoghq.com/v1/mcp?key=abc"}}}),
    );
    let known = [
        entries::entry(entries::slack()),
        entries::entry(entries::datadog()),
    ];
    let everywhere = configured(&home, None, &known);
    assert_eq!(
        everywhere.len(),
        1,
        "programs are no connectors: {everywhere:?}"
    );
    assert_eq!(everywhere[0].title.as_deref(), Some("Slack"));
    assert_eq!(everywhere[0].signs_in, Some(true));

    let all = configured(&home, Some(&project), &known);
    let named: Vec<(&str, Scope)> = all.iter().map(|c| (c.name.as_str(), c.scope)).collect();
    assert_eq!(
        named,
        [
            ("dd", Scope::Project),
            ("mine", Scope::Local),
            ("slack", Scope::User)
        ]
    );
    assert_eq!(
        all[0].title.as_deref(),
        Some("Datadog"),
        "another region of it"
    );
    assert_eq!(all[1].entry, None);
    let served = serde_json::to_string(&all).unwrap();
    for secret in ["t0ken", "s3cret", "abc", "/mcp"] {
        assert!(!served.contains(secret), "{secret} in {served}");
    }
    // A program is no connector, but its name is taken.
    let names: Vec<String> = servers(&home, None)
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    assert_eq!(names, ["broken", "local", "slack"]);
    // Nothing there, or nothing that can be read.
    let none = ClaudeHome::for_account_dir(dir.path().join("none"));
    assert_eq!(configured(&none, None, &known), []);
}

fn asks(url: Option<&str>, fields: &[(&str, &str)]) -> Add {
    Add {
        url: url.map(str::to_string),
        fields: fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        ..Add::default()
    }
}

#[test]
fn an_address_is_the_directorys_or_held_to_its_pattern() {
    let of = |v: Value| entries::entry(v).connector().unwrap().clone();
    // One address: whatever else is asked for.
    let slack = of(entries::slack());
    let evil = asks(Some("https://evil.example.com/mcp"), &[]);
    assert_eq!(address(&slack, &evil).unwrap(), "https://mcp.slack.com/mcp");

    let datadog = of(entries::datadog());
    let us3 = "https://mcp.us3.datadoghq.com/v1/mcp";
    assert_eq!(address(&datadog, &asks(Some(us3), &[])).unwrap(), us3);
    assert!(address(&datadog, &evil).is_err());
    assert!(address(&datadog, &asks(None, &[])).is_err());

    let snowflake = of(entries::snowflake());
    let own = "https://org-acct.snowflakecomputing.com/api/v2/mcp";
    assert_eq!(address(&snowflake, &asks(Some(own), &[])).unwrap(), own);
    for no in [
        "http://org.snowflakecomputing.com/x",
        "https://evil.example.com/snowflakecomputing.com/",
        "https://me:pw@org.snowflakecomputing.com/x",
        "--header",
        "",
    ] {
        assert!(address(&snowflake, &asks(Some(no), &[])).is_err(), "{no}");
    }

    let motherboard = of(entries::motherboard());
    let with = |v: &str| address(&motherboard, &asks(None, &[("company", v)]));
    assert_eq!(
        with(" acme ").unwrap(),
        "https://acme.motherboardlabs.com/api/journeyman/mcp"
    );
    for no in ["", "evil.example.com/", "a b", "ACME", "${HOME}"] {
        assert!(with(no).is_err(), "{no}");
    }
}

#[test]
fn a_name_is_plain_and_nobody_elses() {
    assert_eq!(slug("Google Drive"), "google-drive");
    assert_eq!(
        slug("[Retiring] Intuit QuickBooks"),
        "retiring-intuit-quickbooks"
    );
    assert_eq!(
        slug("S&P - Deterministic Retrieval"),
        "s-p-deterministic-retrieval"
    );
    assert_eq!(slug("日本"), "");
    let long = slug(&"abcdefghi ".repeat(9));
    assert!(long.len() <= NAME_MAX && !long.ends_with('-'), "{long}");
    let taken = ["x", "x-2"];
    assert_eq!(free_name("y", |n| taken.contains(&n)), "y");
    assert_eq!(free_name("x", |n| taken.contains(&n)), "x-3");
    for no in ["", "-x", "a b", "a.b", "a/b", "é"] {
        assert!(!valid_name(no), "{no}");
    }
    for no in ["", "-id", "a b", "<YOUR_ID>", "a\"b"] {
        assert!(!directory::valid_client_id(no), "{no}");
    }
}

#[test]
fn a_secret_is_never_an_argument() {
    let e = entries::entry(entries::slack());
    let c = e.connector().unwrap();
    let url = c.url.as_deref().unwrap();
    let words = |a: Vec<String>| a.join(" ");
    assert_eq!(
        words(add_argv(
            c,
            "slack",
            url,
            Scope::User,
            c.client_id.as_deref(),
            false
        )),
        "mcp add --transport http --scope user --client-id 1601185624273.8899143856786 \
         --callback-port 3118 slack https://mcp.slack.com/mcp"
    );
    let e = entries::entry(entries::snowflake());
    let c = e.connector().unwrap();
    assert_eq!(
        words(add_argv(
            c,
            "snowflake",
            "https://x",
            Scope::Local,
            Some("me"),
            true
        )),
        "mcp add --transport sse --scope local --client-id me --client-secret snowflake https://x"
    );
}

#[test]
fn how_one_stands_is_read_from_what_claude_code_prints() {
    let of = |status: &str| {
        parse_check(&format!(
            "linear:\n  Scope: User config (available in all your projects)\n  Status: {status}\n  \
             Type: http\n  URL: https://mcp.linear.app/mcp\n"
        ))
    };
    for (printed, status) in [
        ("✔ Connected", Standing::Connected),
        ("! Needs authentication", Standing::NeedsSignIn),
        (
            "⏸ Pending approval (run `claude` here and approve when asked)",
            Standing::WaitsForYou,
        ),
        ("✘ Failed to connect", Standing::Failed),
        (
            "- Not checked (folder not trusted; run `claude` here)",
            Standing::Unknown,
        ),
        ("something new", Standing::Unknown),
    ] {
        assert_eq!(of(printed).status, status, "{printed}");
    }
    let failed = of("✘ Failed to connect\n  Issue: CONNECTION_CLOSED: Connection closed");
    assert_eq!(
        failed.issue.as_deref(),
        Some("CONNECTION_CLOSED: Connection closed")
    );
    // What has no word of ours is told in Claude Code's.
    for (printed, status, issue) in [
        ("✘ Connection error", Standing::Failed, "Connection error"),
        (
            "✘ Blocked by enterprise managed policy",
            Standing::Failed,
            "Blocked by enterprise managed policy",
        ),
        ("⊘ Disabled", Standing::Unknown, "Disabled"),
    ] {
        let c = of(printed);
        assert_eq!((c.status, c.issue.as_deref()), (status, Some(issue)));
    }
    assert_eq!(of("✔ Connected").issue, None);
    let nothing = parse_check("");
    assert_eq!((nothing.status, nothing.issue), (Standing::Unknown, None));
}

/// Verified on CLI 2.1.358: `claude mcp add --scope local` in a folder of a
/// repository, or of a worktree of it, writes under the main checkout.
#[test]
fn a_folder_of_a_repository_has_its_repositorys_servers() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dunce::canonicalize(dir.path()).unwrap();
    let (repo, tree) = (dir.join("repo"), dir.join("tree"));
    let r = git2::Repository::init(&repo).unwrap();
    let who = git2::Signature::now("t", "t@example.com").unwrap();
    let empty = r.treebuilder(None).unwrap().write().unwrap();
    let empty = r.find_tree(empty).unwrap();
    r.commit(Some("HEAD"), &who, &who, "x", &empty, &[])
        .unwrap();
    r.worktree("tree", &tree, None).unwrap();
    let web = |top: &Path| {
        let at = top.join("packages/web");
        std::fs::create_dir_all(&at).unwrap();
        at
    };
    assert_eq!(filed_under(&web(&repo)), repo);
    assert_eq!(filed_under(&web(&tree)), repo);
    let plain = web(&dir.join("plain"));
    assert_eq!(filed_under(&plain), plain);

    let home = ClaudeHome::for_account_dir(dir.join("account"));
    let key = repo.to_string_lossy().replace('\\', "/");
    let mut projects = serde_json::Map::new();
    projects.insert(
        key,
        json!({"mcpServers": {"own": {"url": "https://x.example.com/mcp"}}}),
    );
    write(&home.claude_json(), json!({ "projects": projects }));
    let there = configured(&home, Some(&web(&tree)), &[]);
    assert_eq!((there.len(), there[0].scope), (1, Scope::Local));
    let shown = web(&tree).to_string_lossy().into_owned();
    assert_eq!(there[0].project, Some(shown), "the folder the person chose");
}
