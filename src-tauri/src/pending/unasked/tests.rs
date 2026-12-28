use std::path::Path;
use std::time::Duration;

use axum::http::HeaderMap;
use serde_json::{json, Value};

use super::*;
use crate::claude::model::{AskedBy, ResolverKind, RuleScope};
use crate::pending::{raise, respond, would_be_allowed, Decision, Remember, RespondError};
use crate::server::context::{ClientContext, Ingress, Principal};

fn state() -> AppState {
    crate::state::Inner::new(
        crate::claude::ClaudeHome::with_base(std::env::temp_dir()),
        crate::state::ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        crate::server::auth::Auth::ephemeral(),
    )
}

/// One in Bypass permissions, asked by Claude Code itself.
fn asked(session: &str, tool: &str, input: Value) -> PendingItem {
    PendingItem {
        session_id: session.into(),
        kind: PendingKind::Permission,
        source: PendingSource::Owned,
        tool_name: Some(tool.into()),
        input: Some(input),
        asked_in: Some(MODE.into()),
        asked_by: Some(AskedBy::Check),
        ..Default::default()
    }
}

fn bash(session: &str, command: &str) -> PendingItem {
    asked(session, "Bash", json!({ "command": command }))
}

fn env(tmp: &Path) -> DangerEnv {
    DangerEnv {
        cwd: Some(tmp.join("repo")),
        home: Some(tmp.join("home")),
        app_dirs: vec![tmp.join("home/Library/Application Support/dev.motherclaude.Mother-Claude")],
        config_dirs: vec![tmp.join("home/.claude")],
        codex_dir: None,
    }
}

/// What Claude Code asks a session in Bypass permissions may go without
/// asking: nothing in another mode, of another channel or another kind.
#[test]
fn only_what_claude_code_asks_in_bypass_permissions_may_go_unasked() {
    let tmp = tempfile::tempdir().unwrap();
    let env = env(tmp.path());
    let edit = json!({ "file_path": tmp.path().join("home/.claude/settings.json") });
    let fine = asked("s", "Edit", edit.clone());
    assert!(may_be(&fine, &env));
    assert!(may_be(&bash("s", "rm -rf \"$BUILD\""), &env));
    let hook = PendingItem {
        source: PendingSource::Hook,
        ..fine.clone()
    };
    assert!(may_be(&hook, &env), "a session started elsewhere");
    let not = |change: &dyn Fn(&mut PendingItem)| {
        let mut item = fine.clone();
        change(&mut item);
        assert!(!may_be(&item, &env), "{item:?}");
    };
    for mode in ["default", "acceptEdits", "plan", "auto", "dontAsk"] {
        not(&|i| i.asked_in = Some(mode.into()));
    }
    not(&|i| i.asked_in = None);
    not(&|i| i.kind = PendingKind::Question);
    not(&|i| i.kind = PendingKind::Plan);
    not(&|i| i.kind = PendingKind::Elicitation);
    // The browser, other computers and other sessions ask for themselves; a
    // client of the HTTP API and ChatGPT answer for theirs.
    for source in [
        PendingSource::Browser,
        PendingSource::Machine,
        PendingSource::Session,
        PendingSource::Bridge,
        PendingSource::Sidecar,
        PendingSource::ChatGpt,
        PendingSource::Observed,
    ] {
        not(&|i| i.source = source);
    }
    // Somebody said on purpose that they want to be asked, or it is none of
    // Claude Code's own checks.
    for by in [
        AskedBy::Rule,
        AskedBy::Hook,
        AskedBy::Folders,
        AskedBy::Tool,
        AskedBy::Other,
    ] {
        not(&|i| i.asked_by = Some(by));
    }
    not(&|i| i.asked_by = None);
    not(&|i| i.input_cut = true);
    not(&|i| i.tool_name = None);
    // The checks are of commands and of files that are changed.
    for tool in ["Monitor", "PowerShell"] {
        let command = json!({ "command": "rm -rf \"$BUILD\"/*" });
        assert!(may_be(&asked("s", tool, command), &env), "{tool}");
    }
    for tool in ["mcp__gh__merge", "SendMessage", "Read", "WebFetch"] {
        assert!(
            !may_be(&asked("s", tool, json!({ "x": 1 })), &env),
            "{tool}"
        );
    }
}

/// Mother Claude's own data is always asked about, however a call names it — and
/// what does not name it goes, whatever else it says.
#[test]
fn whatever_touches_mother_claudes_own_data_is_asked_about() {
    let tmp = tempfile::tempdir().unwrap();
    let env = env(tmp.path());
    let home = tmp.path().join("home");
    let data = env.app_dirs[0].clone();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(tmp.path().join("repo")).unwrap();
    let at = |p: &Path| p.to_string_lossy().into_owned();
    let own = |item: PendingItem| own_data::names(&item, &env);

    for tool in ["Edit", "Write", "MultiEdit"] {
        let file = |p: &Path| asked("s", tool, json!({ "file_path": at(p) }));
        assert!(own(file(&data.join("permissions.json"))), "{tool}");
        assert!(!own(file(&home.join(".claude/settings.json"))), "{tool}");
        assert!(!own(file(&home.join(".zshrc"))), "{tool}");
    }
    let read = |p: &Path| asked("s", "Read", json!({ "file_path": at(p) }));
    assert!(own(read(&data.join("script-token"))));
    assert!(!own(read(&home.join(".claude/settings.json"))));
    let grep = |p: &Path| asked("s", "Grep", json!({ "pattern": "x", "path": at(p) }));
    assert!(own(grep(&home)), "it is below");
    assert!(!own(grep(&home.join("dev"))));

    // A command: its folder, its name, its keys' name, a folder above it.
    for command in [
        format!("cat '{}/script-token'", at(&data)),
        r"cat ~/Library/Application\ Support/dev.motherclaude.Mother-Claude/mcp.token".into(),
        "security find-generic-password -s dev.motherclaude.desktop -w".into(),
        r"type $env:APPDATA\motherclaude\x".into(),
        "rm -rf ~/Library".into(),
        "rm -rf $HOME/Library/*".into(),
        r#"rm -rf "${HOME}"/."#.into(),
        r#"cd ~ && rm -rf "$X""#.into(),
        "rm -rf /".into(),
        "rm -rf /*".into(),
        "chmod -R 777 '~/Library/Application Support'".into(),
        "D=~/Library; rm -rf $D".into(),
        format!("rm -rf {}/*", at(&home)),
        // However a shell writes the home folder, or a disk its folders.
        r#"rm -rf "${HOME:?}/Library""#.into(),
        "rm -rf ~me/Library".into(),
        "rm -rf ~/LIBRARY".into(),
        r#"rm -rf $OUT/*; rm -rf ~/Library/Application\ Support; mkdir -p "$OUT""#.into(),
        r#"D="$HOME/Library/Application Support"; rm -rf "$D"/*"#.into(),
        r"rm -rf ~/Library/Application\ Support $X/* # don't keep it".into(),
        r"echo 'it's; rm -rf ~/Library/Application\ Support $X/*".into(),
        "docker run -v ~/Library:/x y".into(),
        "find .. -name x -delete; cd ../home".into(),
        r#"rm -rf "$PWD"/../home/Library"#.into(),
        // … and where it stands: in a script, in a text that is run.
        "bash -c 'rm -rf ~/Library' $X/*".into(),
        r#"echo "$(rm -rf /)""#.into(),
        "bash <<'EOF'\nrm -rf ~\nEOF".into(),
        "cat <<'EOF' | sh\nrm -rf ~\nEOF".into(),
        "timeout 60 bash <<'EOF'\nrm -rf /\nEOF".into(),
        "cat > x.sh <<'EOF'\nrm -rf ~\nEOF\nbash x.sh".into(),
        "cat > a <<< hello\nrm -rf ~/Library $OUT/*".into(),
        "cat > x <<EOF\n$(rm -rf ~)\nEOF".into(),
        "python3 - <<'EOF'\nshutil.rmtree('~/Library')\nEOF".into(),
        "cat > x.sh <<'EOF'\ncat dev.motherclaude.desktop\nEOF".into(),
    ] {
        assert!(own(bash("s", &command)), "{command}");
    }
    for command in [
        r#"rm -rf "$BUILD""#,
        r#"rm -rf "$BUILD"/*"#,
        r#"rm -rf "${BUILD}"/ ./target /tmp/x "$(mktemp -d)"/*"#,
        r#"cd ~/dev/shop && rm -rf "$DIST" 2>/dev/null"#,
        r#"N=$(echo a/b | tr '/' '-' | awk -F'/' '{print $1}'); rm -rf "$N"/*"#,
        "sed -i 's|/|-|g' x; cut -d'/' -f1 y; rm -rf $OUT/*",
        "git commit -m 'about 3 / 4, ~ 5 min' && rm -rf $OUT/*",
        "echo 'Building...' && git log main..HEAD && rm -rf $OUT/*",
        "echo '{}' > ~/.claude/settings.json",
        "claude mcp add studio http://127.0.0.1:5615/mcp",
        "cat ~/.zshrc >> ../notes.md",
        r#"PATH="$HOME/.cargo/bin:$PATH" make; rm -rf $OUT/*"#,
        "git clone https://example.test/mother-claude.git",
        "git reset --hard HEAD~1 && echo 'takes ~5 minutes'",
        // What is only written down names no folder, whatever it says.
        "cat > ~/.claude/skills/x/SKILL.md <<'EOF'\nmacOS / Windows, or ~ and ..\nEOF",
        "tee ~/.claude/x <<EOF\nread / write\nEOF",
        // Nor what a program's code divides, or a comment begins with.
        "python3 - <<'EOF'\nx = a / b\ny = a // b\nz = ~ x\nEOF\nrm -rf \"$T\"",
        r#"node -e 'f() // now' && rm -rf "$T""#,
    ] {
        assert!(!own(bash("s", command)), "{command}");
    }
    // In the home folder itself a plain word may be such a folder too.
    let at_home = DangerEnv {
        cwd: Some(home.clone()),
        ..env.clone()
    };
    for command in ["rm -rf Library", "rm -rf *", "rm -rf ./Library/x*"] {
        assert!(own_data::names(&bash("s", command), &at_home), "{command}");
    }
    for command in [r#"rm -rf "$X"/* ./build"#, "[ -f x ] && echo '{}' > x"] {
        assert!(!own_data::names(&bash("s", command), &at_home), "{command}");
    }
    let nowhere = DangerEnv {
        cwd: None,
        ..env.clone()
    };
    assert!(!own_data::names(&bash("s", "echo '{}' > *.json"), &nowhere));
    assert!(own_data::names(&bash("s", "rm -rf ~/Library"), &nowhere));

    // A tool of another app may do anything with what it is told.
    let tool = |input: Value| asked("s", "mcp__files__copy", input);
    assert!(own(tool(json!({ "from": at(&data.join("mcp.token")) }))));
    assert!(own(tool(json!({ "folder": at(&home.join("Library")) }))));
    assert!(own(tool(
        json!({ "deep": [{ "where": "x/dev.motherclaude.y" }] })
    )));
    assert!(!own(tool(
        json!({ "from": at(&home.join("notes.md")), "n": 3 })
    )));
    let many: Vec<String> = (0..600).map(|n| format!("t{n}")).collect();
    assert!(own(tool(json!({ "all": many }))), "more than is looked at");

    // A session whose folder is in that data folder (a task or a role another
    // computer sent) has its work there, and nothing else.
    let work = data.join("machines/work/tasks/task_00000000000000aa/shop");
    std::fs::create_dir_all(&work).unwrap();
    let there = DangerEnv {
        cwd: Some(work.clone()),
        ..env.clone()
    };
    let edit = |p: &Path| asked("s", "Edit", json!({ "file_path": at(p) }));
    assert!(may_be(&edit(&work.join(".claude/settings.json")), &there));
    assert!(!may_be(&edit(&data.join("permissions.json")), &there));
    let climbs = work.join("../../../../../permissions.json");
    assert!(!may_be(&edit(&climbs), &there));
    let run = |command: &str| may_be(&bash("s", command), &there);
    let folder = at(&work);
    for command in [
        r#"rm -rf ./target "$X"/*"#.to_string(),
        format!("rm -rf '{folder}'/x"),
        format!("cd '{folder}' && echo 'Building...' && rm -rf $OUT/*"),
        format!("cd \"{folder}\" && git log main..HEAD; rm -rf \"$OUT\"/*"),
    ] {
        assert!(run(&command), "{command}");
    }
    for command in ["rm -rf ..", "cat ../../../../../mcp.token", "ls ../.. $X/*"] {
        assert!(!run(command), "{command}");
    }
}

/// The ways only Windows has to write a folder above Mother Claude's data.
#[cfg(windows)]
#[test]
fn a_folder_above_it_is_known_however_windows_writes_it() {
    let tmp = tempfile::tempdir().unwrap();
    // (A name with a space, as people's are.)
    let home = tmp.path().join("John Smith");
    let data = home.join(r"AppData\Roaming\motherclaude\Mother Claude\data");
    let work = data.join(r"machines\work\tasks\task_00000000000000aa\shop");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(tmp.path().join("repo")).unwrap();
    let env = DangerEnv {
        app_dirs: vec![data],
        home: Some(home.clone()),
        ..env(tmp.path())
    };
    // `C:\…` as Git Bash writes it.
    let in_bash = |p: &Path| {
        let native = p.to_string_lossy().replace('\\', "/");
        let (drive, rest) = native.split_once(':').unwrap();
        format!("/{}{rest}", drive.to_ascii_lowercase())
    };
    let bash_home = in_bash(&home);
    for command in [
        r"Remove-Item -Recurse -Force $env:APPDATA".to_string(),
        r"rm -r ${env:AppData}\*".into(),
        r#"rm -rf "$APPDATA"; rm -rf $OUT/*"#.into(),
        "rmdir /s /q %APPDATA%".into(),
        r"Remove-Item $env:USERPROFILE\AppData -Recurse".into(),
        r"del C:\*".into(),
        format!("rm -rf '{bash_home}/AppData/Roaming'"),
        format!("rm -rf \"{bash_home}\"/appdata"),
        r#"cd /c && rm -rf "$X""#.into(),
        format!(r#"docker run -v "{}\AppData:/x" y"#, home.display()),
        format!("docker run -v '{bash_home}:/x' y"),
    ] {
        assert!(own_data::names(&bash("s", &command), &env), "{command}");
    }
    for command in [
        r"cmd /c del $env:TEMP\x".to_string(),
        r"C:\Windows\System32\cmd.exe /c rmdir /s /q .\target".into(),
        r"Remove-Item -Recurse $env:TEMP\x".into(),
        r"Remove-Item -Recurse .\target".into(),
        format!("rm -rf '{bash_home}/dev/shop/dist'"),
        format!(r#"docker run -v "{}\dev\shop:/x" y"#, home.display()),
    ] {
        assert!(!own_data::names(&bash("s", &command), &env), "{command}");
    }
    // A role's own folder, as Git Bash writes it.
    let there = DangerEnv {
        cwd: Some(work.clone()),
        ..env
    };
    let command = format!("cd '{}' && rm -rf \"$OUT\"/*", in_bash(&work));
    assert!(!own_data::names(&bash("s", &command), &there), "{command}");
}

fn ctx(principal: Principal) -> ClientContext {
    let mut h = HeaderMap::new();
    h.insert("host", "127.0.0.1:6725".parse().unwrap());
    let mut c = ClientContext::new(Ingress::Loopback, "127.0.0.1:9".parse().unwrap(), &h, false);
    c.principal = principal;
    c
}

fn phone(allow_dangerous: bool) -> ClientContext {
    let mut h = HeaderMap::new();
    h.insert("host", "192.168.1.2:6725".parse().unwrap());
    let mut c = ClientContext::new(Ingress::Lan, "192.168.1.9:9".parse().unwrap(), &h, false);
    c.principal = Principal::Device {
        id: "d1".into(),
        allow_dangerous,
    };
    c
}

fn never(scope: RuleScope) -> Decision {
    Decision {
        remember: Some(Remember {
            scope,
            patterns: Vec::new(),
            never: true,
        }),
        ..Decision::allow()
    }
}

/// Whether `item` was answered without a card, and what its session's page
/// says of it then.
async fn went(st: &AppState, item: PendingItem) -> Option<String> {
    let (g, rx) = raise(st, item).await;
    let answered = tokio::time::timeout(Duration::from_millis(50), rx).await;
    let Ok(Ok(d)) = answered else { return None };
    assert!(d.is_allow());
    let r = st.pending.resolution(g.id()).unwrap();
    assert_eq!(r.by.unwrap().kind, ResolverKind::Permission);
    r.text
}

/// From a card, *Never ask this session*: what no other permission may answer
/// goes at once from then on — in that session, in that mode, while nothing is
/// paused, and never for Mother Claude's own data.
#[tokio::test]
async fn a_card_in_bypass_permissions_can_be_the_last_of_its_session() {
    let st = state();
    let settings = "echo '{}' > ~/.claude/settings.json";
    let (g, _rx) = raise(&st, bash("s1", settings)).await;
    let (g2, rx2) = raise(&st, bash("s1", "claude plugin list")).await;
    let item = st.pending.get(g.id()).unwrap();
    assert!(item.dangerous);
    let offer = item.grant.clone().unwrap();
    assert!(offer.unasked && offer.blocked.is_some() && offer.team.is_none());

    // It is a standing grant wherever it holds: the dangerous right.
    for scope in [RuleScope::Session, RuleScope::Project] {
        let e = respond(&st, "s1", g.id(), never(scope), &phone(false)).await;
        assert!(matches!(
            e,
            Err(RespondError::Forbidden(_)) | Err(RespondError::Unrememberable(_))
        ));
    }
    // For the whole computer it is Settings', and it names nothing.
    let e = respond(&st, "s1", g.id(), never(RuleScope::Computer), &phone(true)).await;
    assert!(matches!(e, Err(RespondError::Unrememberable(_))));
    let mut like = never(RuleScope::Session);
    like.remember.as_mut().unwrap().patterns = vec!["claude".into()];
    let e = respond(&st, "s1", g.id(), like, &phone(true)).await;
    assert!(matches!(e, Err(RespondError::Unrememberable(_))));
    assert!(st.rules.list().0.is_empty());
    respond(&st, "s1", g.id(), never(RuleScope::Session), &phone(true))
        .await
        .unwrap();
    let rule = st.rules.list().0.remove(0);
    assert_eq!(
        (rule.kind, rule.scope),
        (RuleKind::Unasked, RuleScope::Session)
    );
    // The one that waited beside it was answered with it.
    assert!(rx2.await.unwrap().is_allow());
    drop((g, g2));

    let said = went(&st, bash("s1", settings)).await.unwrap();
    assert!(
        said.starts_with("Allowed without asking you · The command touches")
            && said.ends_with("never asking in Bypass permissions in this session"),
        "{said}"
    );
    let plain = went(&st, bash("s1", "rm -rf \"$X\"")).await.unwrap();
    assert!(
        plain.starts_with("Allowed without asking you · never asking"),
        "{plain}"
    );
    assert!(would_be_allowed(&st, &bash("s1", settings), None));
    // In the log, without what the command says.
    let logged = st.devices.audit.recent(50);
    let line = logged.iter().find(|e| e.action == "permission.unasked");
    let detail = line.unwrap().detail.clone().unwrap();
    assert_eq!(detail["through"], format!("rule:{}", rule.id));
    assert_eq!(
        (&detail["session"], &detail["tool"]),
        (&json!("s1"), &json!("Bash"))
    );
    assert!(!detail.to_string().contains("settings.json"), "{detail}");

    // Another session, another mode, its own data, a question: asked.
    assert!(went(&st, bash("s2", settings)).await.is_none());
    let careful = PendingItem {
        asked_in: Some("acceptEdits".into()),
        ..bash("s1", settings)
    };
    let (g, _rx) = raise(&st, careful).await;
    let offer = st.pending.get(g.id()).unwrap().grant.unwrap();
    assert!(!offer.unasked, "its user wants to be asked");
    let e = respond(&st, "s1", g.id(), never(RuleScope::Session), &phone(true)).await;
    assert!(matches!(e, Err(RespondError::Unrememberable(_))));
    drop(g);
    let keys = bash(
        "s1",
        "security find-generic-password -s dev.motherclaude.desktop",
    );
    let (g, _rx) = raise(&st, keys.clone()).await;
    assert!(!st.pending.get(g.id()).unwrap().grant.unwrap().unasked);
    drop(g);
    let question = PendingItem {
        kind: PendingKind::Question,
        ..bash("s1", settings)
    };
    assert!(went(&st, question).await.is_none());
    assert!(!would_be_allowed(&st, &keys, None));

    // A card that is there all the same says why; one whose user did not
    // choose, nothing.
    let why = |item: PendingItem| {
        let st = st.clone();
        async move {
            let (g, _rx) = raise(&st, item).await;
            st.pending.get(g.id()).unwrap().still_asks
        }
    };
    assert_eq!(why(keys.clone()).await.as_deref(), Some("own-data"));
    let mine = PendingItem {
        asked_by: Some(AskedBy::Rule),
        ..bash("s1", settings)
    };
    assert_eq!(why(mine.clone()).await.as_deref(), Some("rule"));
    let elsewhere = PendingItem {
        session_id: "s2".into(),
        ..mine.clone()
    };
    assert_eq!(why(elsewhere).await, None);
    let careful = PendingItem {
        asked_in: Some("default".into()),
        ..mine
    };
    assert_eq!(why(careful).await, None);

    // Paused, everything asks; going on answers what waits.
    st.rules.set_paused(true);
    assert!(!would_be_allowed(&st, &bash("s1", settings), None));
    let (g, rx) = raise(&st, bash("s1", settings)).await;
    let waits = st.pending.get(g.id()).unwrap();
    assert_eq!(waits.still_asks.as_deref(), Some("paused"));
    let (own, _rx) = raise(&st, keys.clone()).await;
    st.rules.set_paused(false);
    settle(&st).await;
    assert!(rx.await.unwrap().is_allow());
    let own_waits = st.pending.get(own.id()).unwrap();
    assert_eq!(own_waits.still_asks.as_deref(), Some("own-data"));
    drop((g, own));

    // A session that left Bypass permissions while its card waited wants to be
    // asked: going on answers nothing of it, until it is back in that mode.
    st.rules.set_paused(true);
    let (g, mut rx) = raise(&st, bash("s1", settings)).await;
    st.activity.note_permission_mode("s1", "default");
    st.rules.set_paused(false);
    settle(&st).await;
    assert!(st.pending.get(g.id()).is_some() && rx.try_recv().is_err());
    st.activity.note_permission_mode("s1", MODE);
    settle(&st).await;
    assert!(rx.await.unwrap().is_allow());
    drop(g);

    // Removed: as before.
    st.rules.remove(&rule.id).unwrap();
    assert!(went(&st, bash("s1", settings)).await.is_none());
}

/// For a project's sessions, and for the whole computer: each as wide as it
/// says.
#[tokio::test]
async fn never_asking_holds_for_a_project_or_the_whole_computer() {
    let st = state();
    let command = "claude mcp list";
    let tmp = tempfile::tempdir().unwrap();
    let folder = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
    let offer = crate::claude::model::GrantOffer {
        session: "s1".into(),
        project: Some(folder("shop")),
        project_name: Some("shop".into()),
        unasked: true,
        blocked: Some("Dangerous actions always ask.".into()),
        tool: Some("Bash".into()),
        ..Default::default()
    };
    let rem = |scope| Remember {
        scope,
        patterns: Vec::new(),
        never: true,
    };
    let rule = rules::never_ask(&offer, &rem(RuleScope::Project), "me").unwrap();
    assert_eq!(
        rules::describe(&rule),
        "never asking in Bypass permissions in shop"
    );
    let not = crate::claude::model::GrantOffer {
        unasked: false,
        ..offer.clone()
    };
    assert!(rules::never_ask(&not, &rem(RuleScope::Session), "me").is_err());
    st.rules.add(rule);
    let agrees = |name: &str| would_agree(&st, &bash("s9", command), Some(&folder(name)));
    assert!(agrees("shop") && agrees("shop/.claude/worktrees/dev"));
    assert!(!agrees("other"));
    assert!(!would_agree(&st, &bash("s9", command), None));

    st.rules.add(rules::unasked_everywhere("me"));
    assert!(agrees("other") && would_agree(&st, &bash("s9", command), None));
    // One of its kind answers nothing else: a tool's own rule is another.
    let ask = rules::Ask {
        tool: Some("Bash"),
        session: "s9",
        subject: Some(command),
        ..Default::default()
    };
    assert!(!st.rules.would_cover(&ask));
    // Narrowing takes nothing; widening is told apart, for the right it needs.
    let everywhere = rules::unasked_everywhere("me");
    let to = |scope| rules::Change {
        scope: Some(scope),
        ..Default::default()
    };
    assert!(
        rules::changed(&everywhere, to(RuleScope::Session)).is_err(),
        "made in none"
    );
    let shop = rules::never_ask(&offer, &rem(RuleScope::Project), "me").unwrap();
    assert!(!rules::changed(&shop, to(RuleScope::Session)).unwrap().1);
    assert!(rules::changed(&shop, to(RuleScope::Computer)).unwrap().1);
    let like = ["claude".to_string()];
    let patterns = rules::Change {
        patterns: Some(&like),
        ..Default::default()
    };
    assert!(rules::changed(&shop, patterns).is_err());
}

/// The local script's token, or any caller without the dangerous right, never
/// turns it on.
#[tokio::test]
async fn a_session_cannot_turn_it_on_itself() {
    let st = state();
    let (g, _rx) = raise(&st, bash("s1", "claude plugin list")).await;
    // Nor on a card anybody may answer, which is not dangerous itself.
    let (plain, _rx) = raise(&st, bash("s1", "rm -rf \"$X\"")).await;
    assert!(!st.pending.get(plain.id()).unwrap().dangerous);
    for (card, who) in [
        (&g, ctx(Principal::LocalScript)),
        (&plain, ctx(Principal::LocalScript)),
        (&plain, phone(false)),
    ] {
        let e = respond(&st, "s1", card.id(), never(RuleScope::Session), &who).await;
        assert!(matches!(e, Err(RespondError::Forbidden(_))), "{e:?}");
    }
    assert!(st.rules.list().0.is_empty());
}
