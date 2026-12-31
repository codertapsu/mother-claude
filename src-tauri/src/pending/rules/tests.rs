use std::time::Duration;

use axum::http::HeaderMap;
use serde_json::json;

use super::*;
use crate::claude::model::{ResolverKind, TalkWith};
use crate::pending::{Decision, Remember};
use crate::server::context::{ClientContext, Ingress, Principal};
use crate::state::AppState;

const MAC: &str = "0123456789abcdef0123456789abcdef";
const PC: &str = "fedcba9876543210fedcba9876543210";

fn rule(kind: RuleKind, tool: Option<&str>, patterns: &[&str], scope: RuleScope) -> Rule {
    Rule {
        id: new_rule_id(),
        kind,
        tool: tool.map(str::to_string),
        patterns: patterns.iter().map(|p| p.to_string()).collect(),
        scope,
        session: Some("s1".into()),
        session_name: "Fix the tests".into(),
        project: Some("/Users/me/shop".into()),
        project_name: "shop".into(),
        machine: matches!(kind, RuleKind::Run | RuleKind::Task).then(|| MAC.to_string()),
        machine_name: "MacBook".into(),
        ungated: false,
        crossing: false,
        with_name: String::new(),
        created_at: now(),
        created_by: "Mac".into(),
        used_at: None,
        uses: 0,
    }
}

fn bash_ask<'a>(session: &'a str, project: Option<&'a str>, command: &'a str) -> Ask<'a> {
    Ask {
        kind: RuleKind::Tool,
        tool: Some("Bash"),
        session,
        folder: project,
        project,
        machine: None,
        subject: Some(command),
        ..Default::default()
    }
}

#[test]
fn tools_belong_to_families_and_each_says_what_its_patterns_name() {
    assert_eq!(family_of("Write"), "Edit");
    assert_eq!(family_of("MultiEdit"), "Edit");
    assert_eq!(family_of("Grep"), "Read");
    assert_eq!(family_of("Bash"), "Bash");
    assert_eq!(
        family_of("mcp__github__create_issue"),
        "mcp__github__create_issue"
    );
    assert_eq!(
        pattern_kind(RuleKind::Tool, Some("Bash")),
        Some(PatternKind::Command)
    );
    assert_eq!(
        pattern_kind(RuleKind::Tool, Some("Edit")),
        Some(PatternKind::Path)
    );
    assert_eq!(
        pattern_kind(RuleKind::Tool, Some("WebFetch")),
        Some(PatternKind::Domain)
    );
    assert_eq!(pattern_kind(RuleKind::Tool, Some("WebSearch")), None);
    assert_eq!(
        pattern_kind(RuleKind::Run, None),
        Some(PatternKind::Command)
    );
    assert_eq!(pattern_kind(RuleKind::Task, None), None);
    assert_eq!(
        subject_of("WebFetch", &json!({"url": "https://Docs.RS./tokio/latest"})).as_deref(),
        Some("docs.rs")
    );
    // However its address is written, and whichever way it is read.
    let page = "mcp__plugin_mother-claude_mc__page_read";
    for url in ["docs.rs/tokio", " https://docs.rs"] {
        assert_eq!(
            subject_of(page, &json!({ "url": url })).as_deref(),
            Some("docs.rs")
        );
    }
    assert_ne!(family_of("Network"), family_of(page));
    assert_eq!(
        pattern_kind(RuleKind::Tool, Some("Network")),
        Some(PatternKind::Domain)
    );
    assert_eq!(
        subject_of("Write", &json!({"file_path": "/a/b.rs", "content": "x"})).as_deref(),
        Some("/a/b.rs")
    );
    assert_eq!(subject_of("Bash", &json!({"command": "  "})), None);
}

#[test]
fn patterns_are_cleaned_and_the_ones_that_would_cover_anything_refused() {
    let c = |p: &str| clean_pattern(PatternKind::Command, p);
    assert_eq!(c("  cargo   test ").as_deref(), Ok("cargo test"));
    assert_eq!(c("cargo test *").as_deref(), Ok("cargo test"));
    assert_eq!(c("npm run build*").as_deref(), Ok("npm run build"));
    assert!(c("cargo test; rm -rf ~").is_err());
    assert!(c("bash").unwrap_err().contains("runs whatever"));
    assert!(c("/usr/bin/sudo make").is_err());
    assert!(c("python").unwrap_err().contains("alone"));
    assert_eq!(c("python -m pytest").as_deref(), Ok("python -m pytest"));
    assert!(c("").is_err() && c("*").is_err());

    let p = |x: &str| clean_pattern(PatternKind::Path, x);
    assert_eq!(p("./src/**").as_deref(), Ok("src/**"));
    assert_eq!(p(r"docs\*.md").as_deref(), Ok("docs/*.md"));
    assert!(p("/etc/**").is_err() && p("../x").is_err() && p("~/x").is_err());
    assert!(p(r"C:\Windows\**").is_err());
    assert!(p("**/**/**/**/**/x").is_err());

    let d = |x: &str| clean_pattern(PatternKind::Domain, x);
    assert_eq!(d("Docs.RS").as_deref(), Ok("docs.rs"));
    assert_eq!(d("*.github.com").as_deref(), Ok("*.github.com"));
    assert_eq!(
        d("https://api.github.com/repos/x").as_deref(),
        Ok("api.github.com")
    );
    assert_eq!(d("localhost").as_deref(), Ok("localhost"));
    assert!(d("not a site").is_err() && d("-x.com").is_err() && d("com").is_err());

    assert_eq!(
        clean_patterns(
            Some(PatternKind::Command),
            &["cargo test".into(), "cargo  test".into()]
        ),
        Ok(vec!["cargo test".to_string()])
    );
    assert!(clean_patterns(None, &["x".into()]).is_err());
    let many: Vec<String> = (0..21).map(|i| format!("make t{i}")).collect();
    assert!(clean_patterns(Some(PatternKind::Command), &many).is_err());
}

#[test]
fn a_rule_applies_to_its_kind_place_and_patterns_only() {
    let shop = "/Users/me/shop";
    // Bash in one session, commands like `cargo test`.
    let r = rule(
        RuleKind::Tool,
        Some("Bash"),
        &["cargo test"],
        RuleScope::Session,
    );
    assert!(applies(&r, &bash_ask("s1", Some(shop), "cargo test --lib")));
    assert!(
        !applies(&r, &bash_ask("s2", Some(shop), "cargo test")),
        "another session"
    );
    assert!(!applies(&r, &bash_ask("s1", Some(shop), "cargo test-foo")));
    assert!(!applies(
        &r,
        &bash_ask("s1", Some(shop), "cargo test; rm -rf ~")
    ));
    let pwsh = Ask {
        tool: Some("PowerShell"),
        ..bash_ask("s1", Some(shop), "cargo test")
    };
    assert!(!applies(&r, &pwsh), "another tool");

    // Every session of the project, any command.
    let r = rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Project);
    assert!(applies(&r, &bash_ask("s9", Some(shop), "anything at all")));
    assert!(applies(&r, &bash_ask("s9", Some("/Users/me/shop/"), "x")));
    assert!(!applies(&r, &bash_ask("s9", Some("/Users/me/other"), "x")));
    assert!(
        !applies(&r, &bash_ask("s9", None, "x")),
        "no project: never by project"
    );

    // File edits: Write is one; patterns are relative to the session's folder.
    let r = rule(
        RuleKind::Tool,
        Some("Edit"),
        &["src/**"],
        RuleScope::Computer,
    );
    let write = |file: &'static str, folder: &'static str| Ask {
        kind: RuleKind::Tool,
        tool: Some("Write"),
        session: "s7",
        folder: Some(folder),
        project: Some(folder),
        machine: None,
        subject: Some(file),
        ..Default::default()
    };
    assert!(applies(&r, &write("/w/app/src/main.rs", "/w/app")));
    assert!(
        applies(&r, &write("src/lib/x.rs", "/w/app")),
        "relative to the folder"
    );
    assert!(!applies(&r, &write("/w/app/docs/a.md", "/w/app")));
    assert!(
        !applies(&r, &write("/w/app/src/../../etc/x", "/w/app")),
        "never outside"
    );
    assert!(!applies(&r, &write("/elsewhere/src/a.rs", "/w/app")));

    // A change of several files: each of them.
    let several = |others: &'static [String]| Ask {
        others,
        ..write("/w/app/src/main.rs", "/w/app")
    };
    let named: &'static [String] = vec!["/w/app/src/main.rs".into(), "src/b.rs".into()].leak();
    let beyond: &'static [String] = vec!["src/b.rs".into(), "/w/app/Cargo.toml".into()].leak();
    let nameless: &'static [String] = vec![String::new()].leak();
    assert!(applies(&r, &several(named)));
    assert!(!applies(&r, &several(beyond)), "one it does not name");
    assert!(!applies(&r, &several(nameless)));

    // Sites.
    let r = rule(
        RuleKind::Tool,
        Some("WebFetch"),
        &["*.github.com", "docs.rs"],
        RuleScope::Computer,
    );
    let fetch = |host: &'static str| Ask {
        kind: RuleKind::Tool,
        tool: Some("WebFetch"),
        session: "s1",
        folder: None,
        project: None,
        machine: None,
        subject: Some(host),
        ..Default::default()
    };
    assert!(applies(&r, &fetch("api.github.com")));
    assert!(applies(&r, &fetch("docs.rs")));
    assert!(!applies(&r, &fetch("github.com")), "*. is the subdomains");
    assert!(!applies(&r, &fetch("evilgithub.com")));
    assert!(!applies(&r, &fetch("docs.rs.evil.com")));

    // Runs: the computer they run on.
    let r = rule(RuleKind::Run, None, &["cargo test"], RuleScope::Computer);
    let run = |machine: &'static str, cmd: &'static str| Ask {
        kind: RuleKind::Run,
        tool: None,
        session: "s1",
        folder: Some(shop),
        project: Some(shop),
        machine: Some(machine),
        subject: Some(cmd),
        ..Default::default()
    };
    assert!(applies(&r, &run(MAC, "cargo test --lib")));
    assert!(!applies(&r, &run(PC, "cargo test")), "another computer");
    assert!(
        !applies(&r, &bash_ask("s1", Some(shop), "cargo test")),
        "not a tool call"
    );
    // Tasks take no patterns.
    let t = rule(RuleKind::Task, None, &[], RuleScope::Project);
    let task = Ask {
        kind: RuleKind::Task,
        subject: None,
        ..run(MAC, "")
    };
    assert!(applies(&t, &task));
}

#[test]
fn a_rule_says_what_it_allows() {
    let r = rule(
        RuleKind::Tool,
        Some("Bash"),
        &["cargo test"],
        RuleScope::Project,
    );
    assert_eq!(describe(&r), "commands like cargo test in shop");
    let r = rule(RuleKind::Tool, Some("Edit"), &[], RuleScope::Session);
    assert_eq!(describe(&r), "file edits in this session");
    let r = rule(RuleKind::Run, None, &[], RuleScope::Computer);
    assert_eq!(describe(&r), "commands on MacBook from any project");
    let r = rule(RuleKind::Tool, Some("mcp__x__y"), &[], RuleScope::Computer);
    assert!(describe(&r).starts_with("mcp__x__y calls everywhere on this "));
}

#[test]
fn the_store_finds_the_narrowest_rule_counts_it_and_keeps_rules_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = Rules::load(Some(dir.path()));
    let wide = store.add(rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Computer));
    let narrow = store.add(rule(
        RuleKind::Tool,
        Some("Bash"),
        &["cargo test"],
        RuleScope::Session,
    ));
    // The same thing again: the one there.
    let again = store.add(rule(
        RuleKind::Tool,
        Some("Bash"),
        &["cargo test"],
        RuleScope::Session,
    ));
    assert_eq!(again.id, narrow.id);
    assert_eq!(store.list().0.len(), 2);

    let hit = store
        .covering(&bash_ask("s1", None, "cargo test --lib"))
        .unwrap();
    assert_eq!(hit.id, narrow.id, "the narrowest");
    assert_eq!(hit.uses, 1);
    let hit = store.covering(&bash_ask("s2", None, "ls")).unwrap();
    assert_eq!(hit.id, wide.id);
    assert!(store.would_cover(&bash_ask("s3", None, "ls")));

    // Paused: nothing is allowed, nothing lost.
    store.set_paused(true);
    assert!(store
        .covering(&bash_ask("s1", None, "cargo test"))
        .is_none());
    assert!(!store.would_cover(&bash_ask("s1", None, "cargo test")));
    let back = Rules::load(Some(dir.path()));
    assert!(back.paused());
    assert_eq!(back.list().0.len(), 2);
    back.set_paused(false);

    // Changing one: narrower is not widening; more is.
    let (r, widened) = back
        .update(&wide.id, patterns(&["npm test".into()]))
        .unwrap();
    assert!(!widened && r.patterns == ["npm test"]);
    let (_, widened) = back
        .update(&wide.id, patterns(&["npm test".into(), "make".into()]))
        .unwrap();
    assert!(widened, "a pattern added");
    let (_, widened) = back.update(&narrow.id, scope(RuleScope::Project)).unwrap();
    assert!(widened, "a wider place");
    assert!(matches!(
        back.update(&narrow.id, patterns(&["bash".into()])),
        Err(RuleError::Invalid(_))
    ));
    assert_eq!(
        back.update("pr_000000000000", Change::default())
            .unwrap_err(),
        RuleError::NotFound
    );

    assert!(back.remove(&wide.id).is_some());
    assert!(back.remove(&wide.id).is_none());
    assert_eq!(Rules::load(Some(dir.path())).list().0.len(), 1);
}

#[test]
fn unreadable_rules_are_skipped_and_old_session_rules_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let old = Rule {
        created_at: 1,
        ..rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Session)
    };
    let kept = rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Project);
    std::fs::write(
        dir.path().join(FILE),
        json!({
            "version": 1,
            "rules": [
                old,
                kept,
                {"id": "nope", "kind": "tool"},
                {"id": "pr_0123456789ab", "kind": "run", "scope": "computer", "createdAt": 1},
                {"id": "pr_0123456789ac", "kind": "tool", "tool": "Bash", "scope": "computer",
                 "patterns": ["bash"], "createdAt": 1}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let store = Rules::load(Some(dir.path()));
    let ids: Vec<String> = store.list().0.into_iter().map(|r| r.id).collect();
    assert_eq!(ids, [kept.id]);
}

#[test]
fn the_old_standing_grants_for_runs_become_rules_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("machines")).unwrap();
    std::fs::write(
        dir.path().join("machines").join("run-grants.json"),
        json!({"version": 1, "grants": [
            {"id": "rg_0123456789ab", "project": "/Users/me/shop", "projectName": "shop",
             "machine": MAC, "prefix": "cargo test", "createdAt": 5, "createdBy": "Mac", "uses": 2}
        ]})
        .to_string(),
    )
    .unwrap();
    let store = Rules::load(Some(dir.path()));
    let (list, _) = store.list();
    assert_eq!(list.len(), 1);
    let r = &list[0];
    assert_eq!(
        (
            r.kind,
            r.scope,
            r.patterns.clone(),
            r.machine.as_deref(),
            r.uses
        ),
        (
            RuleKind::Run,
            RuleScope::Project,
            vec!["cargo test".to_string()],
            Some(MAC),
            2
        )
    );
    // Taken over once: removing it sticks.
    store.remove(&r.id);
    assert!(Rules::load(Some(dir.path())).list().0.is_empty());
}

#[test]
fn a_project_is_its_repository_and_a_worktree_belongs_to_its_project() {
    let dir = tempfile::tempdir().unwrap();
    let shop = dir.path().join("shop");
    std::fs::create_dir_all(shop.join(".git")).unwrap();
    std::fs::create_dir_all(shop.join("src").join("app")).unwrap();
    let wt = shop.join(".claude").join("worktrees").join("frontend");
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::write(wt.join(".git"), "gitdir: x").unwrap();
    let top = shop.display().to_string();
    assert_eq!(
        project_of(&shop.join("src").join("app").display().to_string()),
        top
    );
    assert_eq!(project_of(&wt.display().to_string()), top);
    let plain = dir.path().join("notes");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(
        project_of(&plain.display().to_string()),
        plain.display().to_string(),
        "no repository: the folder itself"
    );
    // A copy of it, made for a team, counts as it: what was allowed in the
    // project holds there, in its roles' worktrees too.
    let pay = dir.path().join("shop-pay");
    let docs = pay.join(".claude").join("worktrees").join("docs");
    std::fs::create_dir_all(pay.join(".git")).unwrap();
    std::fs::create_dir_all(&docs).unwrap();
    let copy = pay.display().to_string();
    assert_eq!(project_of(&copy), copy);
    crate::orchestration::copies::remember_for_test(&copy, &top);
    assert_eq!(project_of(&copy), top);
    assert_eq!(project_of(&docs.display().to_string()), top);
    let rule = Rule {
        project: Some(top.clone()),
        ..rule(RuleKind::Run, None, &[], RuleScope::Project)
    };
    let covers = |project: &str| {
        applies(
            &rule,
            &Ask {
                kind: RuleKind::Run,
                project: Some(project),
                machine: Some(MAC),
                ..Default::default()
            },
        )
    };
    assert!(covers(&top) && covers(&copy));
    assert!(!covers(&plain.display().to_string()));
}

#[test]
fn a_rule_is_made_from_what_the_card_offers() {
    let offer = GrantOffer {
        kind: RuleKind::Tool,
        tool: Some("Bash".into()),
        patterns: Some(PatternKind::Command),
        suggested: vec!["cargo test".into()],
        session: "s1".into(),
        session_name: Some("Fix".into()),
        project: Some("/Users/me/shop".into()),
        project_name: Some("shop".into()),
        ..Default::default()
    };
    let r = rule_from_offer(&offer, RuleScope::Project, &["cargo test *".into()], "Mac").unwrap();
    assert_eq!(r.patterns, ["cargo test"]);
    assert_eq!(r.tool.as_deref(), Some("Bash"));
    assert!(is_rule_id(&r.id));
    let no_project = GrantOffer {
        project: None,
        ..offer.clone()
    };
    assert!(rule_from_offer(&no_project, RuleScope::Project, &[], "Mac").is_err());
    assert!(rule_from_offer(&no_project, RuleScope::Computer, &[], "Mac").is_ok());
    let blocked = GrantOffer {
        blocked: Some("Dangerous.".into()),
        ..offer.clone()
    };
    assert!(rule_from_offer(&blocked, RuleScope::Session, &[], "Mac").is_err());
    let task = GrantOffer {
        kind: RuleKind::Task,
        tool: None,
        patterns: None,
        machine: Some(MAC.into()),
        ..offer
    };
    assert!(rule_from_offer(&task, RuleScope::Session, &["x".into()], "Mac").is_err());
}

// ─────────────────────────────── with the pending store ───────────────────────────────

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

fn bash(session: &str, command: &str) -> PendingItem {
    PendingItem {
        session_id: session.into(),
        kind: PendingKind::Permission,
        source: PendingSource::Owned,
        tool_name: Some("Bash".into()),
        title: format!("Bash: {command}"),
        input: Some(json!({ "command": command })),
        ..Default::default()
    }
}

fn desktop() -> ClientContext {
    let mut h = HeaderMap::new();
    h.insert("host", "127.0.0.1:6725".parse().unwrap());
    let mut c = ClientContext::new(Ingress::Loopback, "127.0.0.1:9".parse().unwrap(), &h, false);
    c.principal = Principal::Desktop;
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

fn remember(scope: RuleScope, patterns: &[&str]) -> Decision {
    Decision {
        remember: Some(Remember {
            scope,
            patterns: patterns.iter().map(|p| p.to_string()).collect(),
            never: false,
        }),
        ..Decision::allow()
    }
}

#[tokio::test]
async fn a_permission_answers_before_a_card_shows_and_a_remembered_answer_makes_one() {
    let st = state();
    // Nothing allows it yet: a card, with what it could remember.
    let (g, _rx) = crate::pending::raise(&st, bash("s1", "cargo test --lib")).await;
    let item = st.pending.get(g.id()).unwrap();
    let offer = item.grant.clone().unwrap();
    assert_eq!(offer.tool.as_deref(), Some("Bash"));
    assert_eq!(offer.patterns, Some(PatternKind::Command));
    assert_eq!(offer.suggested, ["cargo test"]);
    assert!(offer.blocked.is_none());

    // A phone without the dangerous right may remember it for the session,
    // not for the computer.
    let err = crate::pending::respond(
        &st,
        "s1",
        g.id(),
        remember(RuleScope::Computer, &[]),
        &phone(false),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, crate::pending::RespondError::Forbidden(_)));
    let bad = crate::pending::respond(
        &st,
        "s1",
        g.id(),
        remember(RuleScope::Session, &["bash"]),
        &phone(false),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        bad,
        crate::pending::RespondError::Unrememberable(_)
    ));
    crate::pending::respond(
        &st,
        "s1",
        g.id(),
        remember(RuleScope::Session, &["cargo test"]),
        &phone(false),
    )
    .await
    .unwrap();
    let (rules, _) = st.rules.list();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].scope, RuleScope::Session);
    assert_eq!(rules[0].created_by, "a paired device");
    drop(g);

    // The next matching one never shows a card.
    let (g2, rx2) = crate::pending::raise(&st, bash("s1", "cargo test -- --nocapture")).await;
    let d = tokio::time::timeout(Duration::from_secs(2), rx2)
        .await
        .unwrap()
        .unwrap();
    assert!(d.is_allow());
    assert!(st.pending.list("s1").is_empty());
    let r = st.pending.resolution(g2.id()).unwrap();
    assert_eq!(
        r.by.as_ref().map(|b| b.kind),
        Some(ResolverKind::Permission)
    );
    assert_eq!(
        r.text.as_deref(),
        Some("Allowed by your permission · commands like cargo test in this session")
    );
    assert_eq!(st.rules.list().0[0].uses, 1);

    // Another session, another command: cards.
    let (_g3, _rx3) = crate::pending::raise(&st, bash("s2", "cargo test")).await;
    let (_g4, _rx4) = crate::pending::raise(&st, bash("s1", "npm test")).await;
    assert_eq!(st.pending.list("s2").len(), 1);
    assert_eq!(st.pending.list("s1").len(), 1);

    // The desktop may allow every command everywhere — but a dangerous one
    // still asks, and its card says it can't be remembered.
    let id4 = st.pending.list("s1")[0].id.clone();
    crate::pending::respond(
        &st,
        "s1",
        &id4,
        remember(RuleScope::Computer, &[]),
        &desktop(),
    )
    .await
    .unwrap();
    let (_g5, rx5) = crate::pending::raise(&st, bash("s3", "make all")).await;
    assert!(tokio::time::timeout(Duration::from_secs(2), rx5)
        .await
        .unwrap()
        .unwrap()
        .is_allow());
    let (g6, _rx6) = crate::pending::raise(&st, bash("s3", "echo x >> ~/.zshrc")).await;
    let six = st.pending.get(g6.id()).unwrap();
    assert!(six.dangerous);
    assert!(six.grant.unwrap().blocked.is_some());

    // Paused: everything asks again.
    st.rules.set_paused(true);
    let (g7, _rx7) = crate::pending::raise(&st, bash("s3", "make all")).await;
    assert!(st.pending.get(g7.id()).is_some());
}

#[tokio::test]
async fn questions_plans_and_observed_prompts_are_never_answered_by_a_permission() {
    let st = state();
    st.rules.add(Rule {
        tool: Some("AskUserQuestion".into()),
        ..rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Computer)
    });
    let q = PendingItem {
        kind: PendingKind::Question,
        tool_name: Some("AskUserQuestion".into()),
        ..bash("s1", "")
    };
    let (g, _rx) = crate::pending::raise(&st, q).await;
    let item = st.pending.get(g.id()).unwrap();
    assert!(item.grant.is_none());
}

#[tokio::test]
async fn saving_a_permission_answers_the_cards_like_it_already_waiting() {
    let st = state();
    let (g1, _rx1) = crate::pending::raise(&st, bash("s1", "cargo test --lib")).await;
    let (_g2, rx2) = crate::pending::raise(&st, bash("s1", "cargo test --doc")).await;
    let (_g3, _rx3) = crate::pending::raise(&st, bash("s1", "rm -rf build")).await;
    let (_g4, _rx4) = crate::pending::raise(&st, bash("s2", "cargo test")).await;
    assert_eq!(st.pending.all().len(), 4);
    crate::pending::respond(
        &st,
        "s1",
        g1.id(),
        remember(RuleScope::Session, &["cargo test"]),
        &desktop(),
    )
    .await
    .unwrap();
    // The other `cargo test` of that session went ahead; the rest still ask.
    assert!(tokio::time::timeout(Duration::from_secs(2), rx2)
        .await
        .unwrap()
        .unwrap()
        .is_allow());
    let left: Vec<String> = st
        .pending
        .all()
        .into_iter()
        .map(|i| {
            format!(
                "{} {}",
                i.session_id,
                i.input.unwrap()["command"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&"s1 rm -rf build".to_string()));
    assert!(left.contains(&"s2 cargo test".to_string()));
}

#[test]
fn talking_to_other_sessions_is_one_kind_without_a_computer() {
    let shop = "/Users/me/shop";
    let talk = |session: &'static str, project: Option<&'static str>| Ask {
        kind: RuleKind::Sessions,
        tool: None,
        session,
        folder: project,
        project,
        machine: None,
        subject: None,
        ..Default::default()
    };
    // Its one pattern: the other session of a permission between two.
    assert_eq!(
        pattern_kind(RuleKind::Sessions, None),
        Some(PatternKind::Session)
    );
    let r = rule(RuleKind::Sessions, None, &[], RuleScope::Session);
    assert!(applies(&r, &talk("s1", Some(shop))));
    assert!(!applies(&r, &talk("s2", Some(shop))), "another session");
    assert!(
        !applies(&r, &bash_ask("s1", Some(shop), "ls")),
        "not a tool call"
    );
    let p = rule(RuleKind::Sessions, None, &[], RuleScope::Project);
    assert!(applies(&p, &talk("s2", Some(shop))));
    assert!(!applies(&p, &talk("s2", Some("/Users/me/other"))));
    let c = rule(RuleKind::Sessions, None, &[], RuleScope::Computer);
    assert!(applies(&c, &talk("s9", None)));
    // One that names a computer or a tool is not one (a file edited by hand).
    let odd = Rule {
        machine: Some(MAC.into()),
        ..c.clone()
    };
    assert!(!applies(&odd, &talk("s9", None)) && !readable(&odd));
    assert!(readable(&c) && readable(&r));

    // Its words: who talks.
    assert_eq!(describe(&r), "talking to other sessions from this session");
    assert_eq!(describe(&p), "talking to other sessions from shop");
    assert!(describe(&c).starts_with("talking to other sessions from any session on this "));

    // From a card's offer: no computer kept, no patterns but the session it
    // talks to (below).
    let offer = GrantOffer {
        kind: RuleKind::Sessions,
        tool: None,
        patterns: None,
        suggested: Vec::new(),
        session: "s1".into(),
        session_name: Some("Fix the tests".into()),
        project: Some(shop.into()),
        project_name: Some("shop".into()),
        machine: Some(MAC.into()),
        machine_name: None,
        blocked: None,
        ..Default::default()
    };
    let made = rule_from_offer(&offer, RuleScope::Project, &[], "Mac").unwrap();
    assert_eq!(made.kind, RuleKind::Sessions);
    assert!(made.machine.is_none() && made.tool.is_none() && made.patterns.is_empty());
    assert!(readable(&made));
    assert!(rule_from_offer(&offer, RuleScope::Session, &["x".into()], "Mac").is_err());
}

const A: &str = "0f1e2d3c-4b5a-4968-8776-655443322110";
const B: &str = "1a2b3c4d-5e6f-4a0b-8c1d-2e3f4a5b6c7d";
const C: &str = "2b3c4d5e-6f70-4a1b-8c2d-3e4f5a6b7c8d";

fn talk_to<'a>(from: &'a str, to: Option<&'a str>) -> Ask<'a> {
    Ask {
        kind: RuleKind::Sessions,
        session: from,
        folder: Some("/Users/me/shop"),
        project: Some("/Users/me/shop"),
        subject: to,
        ..Default::default()
    }
}

fn patterns(p: &[String]) -> Change<'_> {
    Change {
        patterns: Some(p),
        ..Change::default()
    }
}

fn scope(s: RuleScope) -> Change<'static> {
    Change {
        scope: Some(s),
        ..Change::default()
    }
}

fn ungated_to(ungated: bool) -> Change<'static> {
    Change {
        ungated: Some(ungated),
        ..Change::default()
    }
}

fn between_rule(ungated: bool) -> Rule {
    Rule {
        session: Some(A.into()),
        session_name: "Docs writer".into(),
        with_name: "Video dubbing".into(),
        ungated,
        ..rule(RuleKind::Sessions, None, &[B], RuleScope::Session)
    }
}

#[test]
fn a_permission_between_two_sessions_covers_them_both_ways_and_nothing_else() {
    let r = between_rule(false);
    assert!(readable(&r));
    assert!(applies(&r, &talk_to(A, Some(B))), "A to B");
    assert!(applies(&r, &talk_to(B, Some(A))), "B back to A");
    assert!(!applies(&r, &talk_to(A, Some(C))), "A to a third session");
    assert!(!applies(&r, &talk_to(C, Some(A))), "a third session to A");
    assert!(!applies(&r, &talk_to(B, Some(C))), "B to a third session");
    assert!(!applies(&r, &talk_to(A, None)), "never a start");
    // Claude Code's own prompt for a session tool, before the target is known.
    let any = |from| Ask {
        any_target: true,
        ..talk_to(from, None)
    };
    assert!(applies(&r, &any(A)) && applies(&r, &any(B)));
    assert!(!applies(&r, &any(C)));
    assert_eq!(
        describe(&r),
        "talking between “Docs writer” and “Video dubbing”"
    );

    // Only for one session: a project's or the computer's is not one.
    let wide = Rule {
        scope: RuleScope::Project,
        ..r.clone()
    };
    assert!(!readable(&wide) && !applies(&wide, &talk_to(A, Some(B))));
    assert!(changed(&r, scope(RuleScope::Computer)).is_err());
    // It keeps its other session; dropping it lets A talk to any (more).
    assert!(changed(&r, patterns(&[C.into()])).is_err());
    let (any_one, widened) = changed(&r, patterns(&[])).unwrap();
    assert!(widened && any_one.with_name.is_empty());
    assert!(applies(&any_one, &talk_to(A, Some(C))));

    // The same permission from either side is kept once.
    let rules = Rules::load(None);
    let kept = rules.add(r.clone());
    let back = Rule {
        id: new_rule_id(),
        session: Some(B.into()),
        patterns: vec![A.into()],
        ..r.clone()
    };
    assert_eq!(rules.add(back).id, kept.id);
    assert_eq!(rules.list().0.len(), 1);

    // From a card: only the session it talks to, for this session only.
    let offer = GrantOffer {
        kind: RuleKind::Sessions,
        session: A.into(),
        session_name: Some("Docs writer".into()),
        project: Some("/Users/me/shop".into()),
        with: Some(TalkWith {
            id: B.into(),
            name: "Video dubbing".into(),
            ungated: false,
        }),
        ..Default::default()
    };
    let made = rule_from_offer(&offer, RuleScope::Session, &[B.into()], "Mac").unwrap();
    assert_eq!(made.patterns, [B]);
    assert_eq!(made.with_name, "Video dubbing");
    assert!(!made.ungated && readable(&made));
    assert!(rule_from_offer(&offer, RuleScope::Session, &[C.into()], "Mac").is_err());
    assert!(rule_from_offer(&offer, RuleScope::Project, &[B.into()], "Mac").is_err());
    let no_with = GrantOffer {
        with: None,
        ..offer.clone()
    };
    assert!(rule_from_offer(&no_with, RuleScope::Session, &[B.into()], "Mac").is_err());
}

#[test]
fn sessions_without_permission_prompts_are_covered_only_by_a_permission_that_says_so() {
    let unprompted = |from, to| Ask {
        unprompted: true,
        ..talk_to(from, to)
    };
    let plain = rule(RuleKind::Sessions, None, &[], RuleScope::Computer);
    assert!(applies(&plain, &talk_to(A, Some(B))));
    assert!(!applies(&plain, &unprompted(A, Some(B))));
    let ungated = Rule {
        ungated: true,
        ..plain.clone()
    };
    assert!(readable(&ungated));
    assert!(applies(&ungated, &unprompted(A, Some(B))));
    assert!(applies(&ungated, &talk_to(A, Some(B))), "and the rest");
    assert!(describe(&ungated).ends_with(", even to sessions without permission prompts"));
    let pair = between_rule(true);
    assert!(applies(&pair, &unprompted(B, Some(A))));
    assert!(!applies(&between_rule(false), &unprompted(B, Some(A))));
    assert!(describe(&pair).ends_with(", even without permission prompts"));

    // Only talking to sessions can say so (a file edited by hand is not read).
    let tool = Rule {
        ungated: true,
        ..rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Session)
    };
    assert!(!readable(&tool));
    let bash = rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Session);
    assert!(changed(&bash, ungated_to(true)).is_err());

    // Saying so allows more; taking it back does not.
    assert!(changed(&plain, ungated_to(true)).unwrap().1);
    assert!(!changed(&ungated, ungated_to(false)).unwrap().1);

    // Remembered on a card that is dangerous for that reason: it says so.
    let offer = GrantOffer {
        kind: RuleKind::Sessions,
        session: A.into(),
        project: Some("/Users/me/shop".into()),
        ungated: true,
        ..Default::default()
    };
    assert!(
        rule_from_offer(&offer, RuleScope::Session, &[], "Mac")
            .unwrap()
            .ungated
    );
    assert!(remembers_ungated(&offer, RuleScope::Computer, &[]));
    let quiet = GrantOffer {
        ungated: false,
        ..offer.clone()
    };
    assert!(!remembers_ungated(&quiet, RuleScope::Computer, &[]));

    // Added again saying so, the one kept says so too.
    let rules = Rules::load(None);
    let kept = rules.add(plain.clone());
    let again = rules.add(Rule {
        id: new_rule_id(),
        ..ungated.clone()
    });
    assert_eq!(again.id, kept.id);
    assert!(again.ungated && rules.get(&kept.id).unwrap().ungated);

    // Settings' own: every session, here.
    let everywhere = sessions_everywhere(true, false, "Mac");
    assert!(readable(&everywhere) && everywhere.scope == RuleScope::Computer);
    assert!(applies(&everywhere, &unprompted(C, Some(A))));
}

#[test]
fn between_claude_and_chatgpt_only_a_permission_that_says_so_covers_it() {
    let crossing = |from, to| Ask {
        crossing: true,
        ..talk_to(from, to)
    };
    let both = |from, to| Ask {
        unprompted: true,
        ..crossing(from, to)
    };
    let plain = rule(RuleKind::Sessions, None, &[], RuleScope::Computer);
    assert!(!applies(&plain, &crossing(A, Some(B))));
    let says = Rule {
        crossing: true,
        ..plain.clone()
    };
    assert!(readable(&says));
    assert!(applies(&says, &crossing(A, Some(B))));
    assert!(applies(&says, &talk_to(A, Some(B))), "and the rest");
    assert!(applies(&says, &crossing(A, None)), "a start, the list");
    assert!(!applies(&says, &both(A, Some(B))), "without prompts: no");
    assert!(describe(&says).ends_with(", also between Claude and ChatGPT"));
    let pair = Rule {
        crossing: true,
        ..between_rule(false)
    };
    assert!(applies(&pair, &crossing(B, Some(A))));
    assert!(!applies(&between_rule(false), &crossing(B, Some(A))));
    assert!(!applies(&pair, &crossing(A, None)), "not the list");

    // Only talking to sessions can say so; saying so allows more.
    let bash = rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Session);
    let to = |crossing| Change {
        crossing: Some(crossing),
        ..Change::default()
    };
    assert!(changed(&bash, to(true)).is_err());
    assert!(!readable(&Rule {
        crossing: true,
        ..bash
    }));
    assert!(changed(&plain, to(true)).unwrap().1);
    assert!(!changed(&says, to(false)).unwrap().1);

    // From a card that said so, and only from one.
    let offer = GrantOffer {
        kind: RuleKind::Sessions,
        session: A.into(),
        crossing: true,
        ..Default::default()
    };
    let made = |offer: &GrantOffer| rule_from_offer(offer, RuleScope::Session, &[], "Mac").unwrap();
    assert!(made(&offer).crossing);
    assert!(
        !made(&GrantOffer {
            crossing: false,
            ..offer
        })
        .crossing
    );

    // Added again saying so, the one kept says so too…
    let again = |r: &Rule| Rule {
        id: new_rule_id(),
        ..r.clone()
    };
    let rules = Rules::load(None);
    let kept = rules.add(plain.clone());
    assert_eq!(rules.add(again(&says)).id, kept.id);
    assert!(rules.get(&kept.id).unwrap().crossing);
    // …but one that says something else stays beside it: together they would
    // allow what neither does.
    let ungated = Rule {
        ungated: true,
        ..plain
    };
    let other = rules.add(again(&ungated));
    assert_ne!(other.id, kept.id);
    assert!(!rules.would_cover(&both(A, Some(B))));
    assert!(rules.would_cover(&crossing(A, Some(B))));
    let everything = rules.add(sessions_everywhere(true, true, "Mac"));
    assert!(everything.ungated && everything.crossing);
    assert!(rules.would_cover(&both(A, Some(B))));
    assert_eq!(rules.list().0.len(), 2);
}

fn session_tool_call(session: &str, tool: &str) -> PendingItem {
    PendingItem {
        session_id: session.into(),
        kind: PendingKind::Permission,
        source: PendingSource::Owned,
        tool_name: Some(tool.into()),
        title: "Claude wants to use a tool".into(),
        input: Some(json!({"session": "docs", "message": "hi"})),
        ..Default::default()
    }
}

#[tokio::test]
async fn claude_codes_own_prompt_for_a_session_tool_is_answered_by_talking_to_sessions() {
    let st = state();
    let send = format!("{}session_send", crate::mcp::plugin::TOOL_PREFIX);
    assert!(is_session_tool(&send));
    assert!(!is_session_tool("mcp__other__session_send"));
    assert!(!is_session_tool(&format!(
        "{}browser_click",
        crate::mcp::plugin::TOOL_PREFIX
    )));

    // Its card offers talking to other sessions.
    let (guard, _rx) = crate::pending::raise(&st, session_tool_call(A, &send)).await;
    let item = st.pending.get(guard.id()).unwrap();
    let offer = item.grant.clone().unwrap();
    assert_eq!(offer.kind, RuleKind::Sessions);
    assert!(offer.with.is_none() && !offer.ungated && offer.blocked.is_none());
    // Remembered for this session: answered, and the next asks nothing.
    crate::pending::respond(
        &st,
        A,
        &item.id,
        remember(RuleScope::Session, &[]),
        &desktop(),
    )
    .await
    .unwrap();
    let rule = &st.rules.list().0[0];
    assert_eq!(rule.kind, RuleKind::Sessions);
    let (guard, rx) = crate::pending::raise(&st, session_tool_call(A, &send)).await;
    let decided = crate::pending::wait(rx, Duration::from_secs(1)).await;
    assert!(decided.is_some_and(|d| d.is_allow()), "covered at once");
    drop(guard);
    assert!(crate::pending::would_be_allowed(
        &st,
        &session_tool_call(A, &send),
        None
    ));
    // Another session's call still asks.
    assert!(!crate::pending::would_be_allowed(
        &st,
        &session_tool_call(B, &send),
        None
    ));
    // A permission between two sessions covers its two sessions' calls.
    st.rules.add(between_rule(false));
    assert!(crate::pending::would_be_allowed(
        &st,
        &session_tool_call(B, &send),
        None
    ));
    assert!(!crate::pending::would_be_allowed(
        &st,
        &session_tool_call(C, &send),
        None
    ));
}

/// Files of a run into the session's own folder are a change of its files: what
/// was allowed for looking at runs covers none of it, one for any file does.
#[tokio::test]
async fn files_of_a_run_into_the_project_count_as_a_change_of_files() {
    let tool = format!("{}machine_output", crate::mcp::plugin::TOOL_PREFIX);
    let call = |into: Option<&str>| PendingItem {
        session_id: "s1".into(),
        kind: PendingKind::Permission,
        source: PendingSource::Owned,
        tool_name: Some(tool.clone()),
        input: Some(json!({ "id": "run_1", "artifact": "out/**", "into": into, "replace": true })),
        ..Default::default()
    };
    let shop = Some("/Users/me/shop");
    let allowed = |r: Rule, into: Option<&str>| {
        let st = crate::state::Inner::new(
            crate::claude::ClaudeHome::with_base(std::env::temp_dir()),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
        );
        st.rules.add(r);
        crate::pending::would_be_allowed(&st, &call(into), shop)
    };
    let looks = || rule(RuleKind::Tool, Some(&tool), &[], RuleScope::Project);
    let runs = || rule(RuleKind::Run, None, &[], RuleScope::Project);
    let files = |of: &[&str]| rule(RuleKind::Tool, Some("Edit"), of, RuleScope::Project);
    for r in [looks(), runs()] {
        assert!(
            allowed(r.clone(), None),
            "{r:?}: brought where git ignores it"
        );
        assert!(allowed(r.clone(), Some(" ")), "{r:?}: no folder");
        assert!(!allowed(r.clone(), Some("art")), "{r:?}");
    }
    assert!(allowed(files(&[]), Some("art")));
    assert!(
        !allowed(files(&["art/**"]), Some("art")),
        "nobody knows which"
    );
    let offer = tool_offer(&call(Some("art")), shop, None).unwrap();
    assert_eq!(offer.tool.as_deref(), Some("Edit"));
}

#[test]
fn a_rule_for_another_computer_reads_claude_codes_own_prompt_for_its_tools() {
    let call = |tool: &str, input: Value| PendingItem {
        session_id: "s1".into(),
        kind: PendingKind::Permission,
        source: PendingSource::Owned,
        tool_name: Some(format!("{}{tool}", crate::mcp::plugin::TOOL_PREFIX)),
        input: Some(input),
        ..Default::default()
    };
    let covers = |r: &Rule, item: &PendingItem, machine: Option<&str>| {
        machine_tool_asks(item, Some("/Users/me/shop"), machine)
            .iter()
            .any(|a| applies(r, a))
    };
    let builds = rule(RuleKind::Run, None, &["cargo build"], RuleScope::Project);
    let run = call(
        "machine_run",
        json!({ "command": " cargo build --release" }),
    );
    assert!(covers(&builds, &run, Some(MAC)));
    assert!(!covers(&builds, &run, Some(PC)), "another computer");
    assert!(
        !covers(&builds, &run, None),
        "one no permission answers for"
    );
    let other = call("machine_run", json!({ "command": "cargo publish" }));
    assert!(!covers(&builds, &other, Some(MAC)));
    // One that is still to be chosen: Mother Claude's own card for the run
    // decides, once it is.
    assert!(covers(&builds, &run, Some("has:docker")));
    assert!(!covers(
        &builds,
        &call("machine_task", json!({})),
        Some("any")
    ));
    // A task is no run; what looks at either is covered by both.
    let tasks = rule(RuleKind::Task, None, &[], RuleScope::Session);
    let task = call("machine_task", json!({ "task": "Fix the build" }));
    assert!(covers(&tasks, &task, Some(MAC)) && !covers(&builds, &task, Some(MAC)));
    for look in [
        "machine_list",
        "machine_wait",
        "machine_output",
        "machine_cancel",
        "machine_hold",
    ] {
        let item = call(look, json!({ "id": "run_0123456789abcdef" }));
        assert!(
            covers(&builds, &item, None) && covers(&tasks, &item, None),
            "{look}"
        );
        let here = rule(RuleKind::Tool, Some("Bash"), &[], RuleScope::Computer);
        assert!(!covers(&here, &item, None));
    }
    // Another session's rule, another tool, a prompt nobody can answer.
    let elsewhere = Rule {
        session: Some("s2".into()),
        ..tasks.clone()
    };
    assert!(!covers(&elsewhere, &task, Some(MAC)));
    assert!(machine_tool_asks(&call("session_send", json!({})), None, Some(MAC)).is_empty());
    let observed = PendingItem {
        tool_name: Some("Bash".into()),
        ..run
    };
    assert!(machine_tool_asks(&observed, None, Some(MAC)).is_empty());
}
