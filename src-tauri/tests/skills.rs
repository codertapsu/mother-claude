//! Skills from Mother Claude (docs/SKILLS.md, `claude::skills`), through the
//! API: read in, added to a session, a project or everywhere, promoted and
//! taken back, edited, undone — and refused to whoever may not. A server of
//! our own stands in for GitHub; the config directory, the projects and the
//! data folder are temporary ones. No CLI runs: a running session's part is
//! in `owned.rs`.
#![allow(clippy::disallowed_methods)]

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use mother_claude_lib::claude::model::SessionSummary;
use mother_claude_lib::claude::skills::live;
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::context::Ingress;
use mother_claude_lib::server::ws::ServerEvent;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

const ENDED: &str = "0b9f3c1e-2d4a-4f6b-8c7d-9e0f1a2b3c4d";
const RUNS: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
const PDF: &str = "---\nname: pdf\ndescription: Fill in forms\n---\n\nDo it.\n";

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("http://{addr}")
}

/// The app, a person's home with `.claude` in it, a project with a git
/// repository, and two sessions in that: one ended, one in a terminal.
struct World {
    st: AppState,
    base: String,
    home: PathBuf,
    project: PathBuf,
}

async fn world() -> World {
    world_in(kept::tempdir().unwrap().keep()).await
}

async fn world_in(root: PathBuf) -> World {
    let root = dunce::canonicalize(&root).unwrap();
    let (home, project) = (root.join("home"), root.join("home/work/shop"));
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(project.join("packages/web")).unwrap();
    git2::Repository::init(&project).unwrap();
    let auth = Auth {
        config_dir: Some(root.join("data")),
        ..Auth::ephemeral()
    };
    let config = ServerConfig {
        host: "127.0.0.1".into(),
        port: 0,
    };
    // With a `.claude.json` of its own: never this computer's projects.
    let own = ClaudeHome::for_account_dir(home.join(".claude"));
    let st = Inner::new(own, config, auth);
    let session = |id: &str, name: &str, live: bool| SessionSummary {
        id: id.into(),
        name: name.into(),
        cwd: project.join("packages/web").to_string_lossy().into_owned(),
        project_name: "shop".into(),
        live,
        ..Default::default()
    };
    st.snapshot.write().await.sessions = vec![
        session(ENDED, "The checkout", false),
        session(RUNS, "In a terminal", true),
    ];
    let base = serve(server::router(st.clone())).await;
    World {
        st,
        base,
        home,
        project,
    }
}

impl World {
    async fn as_(&self, token: &str, m: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let url = format!("{}/api{path}", self.base);
        let mut req = reqwest::Client::new()
            .request(m.clone(), url)
            .bearer_auth(token);
        if m != Method::GET {
            req = req.json(&body);
        }
        let r = req.send().await.unwrap();
        let s = r.status();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (s, v) = self
            .as_(&self.st.auth.token, Method::GET, path, Value::Null)
            .await;
        assert_eq!(s, StatusCode::OK, "{path}: {v}");
        v
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        self.as_(&self.st.auth.token, Method::POST, path, body)
            .await
    }

    async fn ok(&self, path: &str, body: Value) -> Value {
        let (s, v) = self.post(path, body).await;
        assert_eq!(s, StatusCode::OK, "{path}: {v}");
        v
    }

    /// Read a skill written in the app.
    async fn written(&self, name: &str) -> String {
        let v = self
            .ok(
                "/skills/read",
                json!({ "from": "written", "name": name, "description": "Take notes",
                        "instructions": "Do it." }),
            )
            .await;
        v["read"].as_str().unwrap().to_string()
    }

    async fn add(&self, name: &str, place: &Value) -> Value {
        let read = self.written(name).await;
        self.ok(
            "/skills",
            json!({ "read": read, "name": name, "place": place }),
        )
        .await
    }

    fn everywhere(&self) -> PathBuf {
        self.home.join(".claude/skills")
    }

    fn in_project(&self) -> PathBuf {
        self.project.join(".claude/skills")
    }
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_default()
}

fn here() -> Value {
    json!({ "level": "everywhere" })
}

fn session(id: &str) -> Value {
    json!({ "level": "session", "session": id })
}

fn has(dir: &Path, name: &str) -> bool {
    dir.join(name).join("SKILL.md").is_file()
}

#[tokio::test]
async fn a_sessions_skill_is_promoted_to_its_project_and_then_everywhere() {
    let w = world().await;
    let project = json!({ "level": "project", "project": w.project });
    let mut bus = w.st.bus.subscribe();
    let done = w.add("notes", &session(ENDED)).await;
    assert_eq!(done["what"], "added");
    assert_eq!(done["loading"], json!({ "state": "whenContinued" }));
    let told =
        std::iter::from_fn(|| bus.try_recv().ok()).any(|e| matches!(*e, ServerEvent::Skills));
    assert!(told, "every client hears of it");
    // Kept by Mother Claude, for that session's next launch only.
    let pack = PathBuf::from(live::launch_dir(&w.st, ENDED).unwrap());
    assert!(has(&pack.join("skills"), "notes"));
    assert_eq!(live::launch_dir(&w.st, RUNS), None);
    assert!(!w.everywhere().exists() && !w.in_project().exists());
    let v = w.get(&format!("/sessions/{ENDED}/skills")).await;
    assert_eq!(v["own"]["can"], true);
    assert_eq!(v["own"]["skills"][0]["command"], "/session:notes");
    assert_eq!(v["project"]["skills"], json!([]));
    assert_eq!(v["project"]["name"], "shop");

    // To the project, at its repository's top.
    let done = w
        .ok(
            "/skills/move",
            json!({ "from": session(ENDED), "name": "notes", "to": project }),
        )
        .await;
    assert_eq!(done["what"], "moved");
    assert!(has(&w.in_project(), "notes"));
    assert_eq!(live::launch_dir(&w.st, ENDED), None, "no longer its own");

    // Everywhere, and a copy stays in the project.
    let up = w
        .ok(
            "/skills/move",
            json!({ "from": project, "name": "notes", "to": here(), "keep": true }),
        )
        .await;
    assert_eq!(up["what"], "copied");
    assert!(has(&w.everywhere(), "notes") && has(&w.in_project(), "notes"));
    let text = std::fs::read_to_string(w.everywhere().join("notes/SKILL.md")).unwrap();
    assert_eq!(
        text,
        "---\nname: notes\ndescription: \"Take notes\"\n---\n\nDo it.\n"
    );

    // And back to one session; then everything as it was, the last first.
    let down = w
        .ok(
            "/skills/move",
            json!({ "from": here(), "name": "notes", "to": session(ENDED) }),
        )
        .await;
    assert!(!has(&w.everywhere(), "notes"));
    assert!(live::launch_dir(&w.st, ENDED).is_some());
    for change in [&down, &up] {
        w.ok("/skills/undo", json!({ "change": change["change"] }))
            .await;
    }
    assert!(!w.everywhere().exists(), "nor the folder made for it");
    assert!(has(&w.in_project(), "notes"));
    let again = json!({ "change": up["change"] });
    let (s, v) = w.post("/skills/undo", again).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "already_undone"));
}

#[tokio::test]
async fn the_overview_shows_every_skill_where_it_applies() {
    // Its project has to be one that is listed: a Mac's temporary folder holds
    // none, nor does Mother Claude's own data folder, where a run from another
    // computer (the Windows suite) has its build folder.
    let place = match cfg!(windows) {
        true => kept::tempdir(),
        false => tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")),
    };
    let place = place.unwrap();
    let w = world_in(place.path().to_path_buf()).await;
    w.add("notes", &here()).await;
    w.add(
        "deploy",
        &json!({ "level": "project", "project": w.project }),
    )
    .await;
    w.add("draft", &session(ENDED)).await;
    // What claude.ai put there, and Claude Code's own trash.
    for p in ["synced/bucket/docx", ".trash/old"] {
        let dir = w.everywhere().join(p);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), PDF).unwrap();
    }
    let v = w.get("/skills").await;
    let all = &v["everywhere"][0];
    assert_eq!(all["account"], "default");
    assert_eq!(all["skills"].as_array().unwrap().len(), 1, "{all}");
    assert_eq!(all["skills"][0]["command"], "/notes");
    assert_eq!(all["skills"][0]["description"], "Take notes");
    assert_eq!(all["synced"], 1);
    // Its session runs in a folder of it; it is one project.
    assert_eq!(v["projects"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["projects"][0]["skills"][0]["name"], "deploy");
    assert_eq!(v["folders"], json!([v["projects"][0]["project"]]));
    // A folder of it means that project too, and is called so.
    let within = json!({ "level": "project", "project": w.project.join("packages/web") });
    let done = w.add("within", &within).await;
    assert_eq!(done["place"], v["projects"][0]["place"]);
    assert!(has(&w.in_project(), "within"));
    w.ok("/skills/undo", json!({ "change": done["change"] }))
        .await;
    assert_eq!(v["sessions"][0]["name"], "The checkout");
    assert_eq!(v["sessions"][0]["skills"][0]["name"], "draft");
    let changes = v["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[0]["name"], "draft", "the newest first");
    let data =
        w.st.auth
            .config_dir
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .into_owned();
    assert!(!v["changes"]
        .to_string()
        .contains(&data.replace('\\', "\\\\")));
}

#[tokio::test]
async fn a_name_that_is_taken_is_replaced_only_when_asked_and_comes_back() {
    let w = world().await;
    std::fs::create_dir_all(w.everywhere().join("notes")).unwrap();
    let file = w.everywhere().join("notes/SKILL.md");
    std::fs::write(&file, "mine").unwrap();
    let read = w.written("notes").await;
    let mut body = json!({ "read": read, "name": "notes", "place": here() });
    let (s, v) = w.post("/skills", body.clone()).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "skill_exists"), "{v}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
    body["replace"] = json!(true);
    let done = w.ok("/skills", body).await;
    assert_eq!(done["what"], "replaced");
    assert_ne!(std::fs::read_to_string(&file).unwrap(), "mine");
    w.ok("/skills/undo", json!({ "change": done["change"] }))
        .await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
}

#[tokio::test]
async fn a_skill_is_changed_only_as_the_person_saw_it() {
    let w = world().await;
    w.add("notes", &here()).await;
    let one = "/skills/skill?level=everywhere&name=notes";
    let look = w.get(one).await;
    assert_eq!(look["notes"], json!([]));
    let edit = |rev: Value, text: &str| json!({ "place": here(), "name": "notes", "rev": rev, "text": text });
    let put = |b: Value| w.as_(&w.st.auth.token, Method::PUT, "/skills/skill", b);
    let (s, done) = put(edit(look["rev"].clone(), "New words.")).await;
    assert_eq!(s, StatusCode::OK, "{done}");
    let (s, v) = put(edit(look["rev"].clone(), "Too late.")).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "skill_changed"));
    assert_eq!(w.get(one).await["text"], "New words.");
    // The undo too: not once somebody went on with it.
    let file = w.everywhere().join("notes/SKILL.md");
    std::fs::write(&file, "By hand.").unwrap();
    let change = json!({ "change": done["change"] });
    let (s, v) = w.post("/skills/undo", change.clone()).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "skill_changed"));
    std::fs::write(&file, "New words.").unwrap();
    w.ok("/skills/undo", change).await;
    assert!(w.get(one).await["text"]
        .as_str()
        .unwrap()
        .contains("Do it."));

    let done = w
        .ok(
            "/skills/remove",
            json!({ "place": here(), "name": "notes" }),
        )
        .await;
    assert!(!has(&w.everywhere(), "notes"));
    assert!(w.everywhere().is_dir(), "its folder stays");
    w.ok("/skills/undo", json!({ "change": done["change"] }))
        .await;
    assert!(has(&w.everywhere(), "notes"));
    // Only what is there, and only by its name.
    for name in ["../notes", "synced", "nothing", "", ".trash"] {
        let (s, v) = w
            .post("/skills/remove", json!({ "place": here(), "name": name }))
            .await;
        assert_eq!(
            (s, code(&v)),
            (StatusCode::NOT_FOUND, "skill_not_found"),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_chosen_folder_is_shown_with_what_it_could_do() {
    let w = world().await;
    let b64 = |t: &str| base64::engine::general_purpose::STANDARD.encode(t);
    let text = "---\nname: PDF Forms\ndescription: Fill in forms\nallowed-tools: Bash(python3 *)\n\
                ---\nToday: !`date`\n";
    let v = w
        .ok(
            "/skills/read",
            json!({ "from": "files", "files": [
                { "path": "pdf/SKILL.md", "data": b64(text) },
                { "path": "pdf/scripts/fill.py", "data": b64("print()") },
                { "path": "pdf/.env", "data": b64("KEY=1") },
                { "path": "pdf/.DS_Store", "data": b64("x") },
            ]}),
        )
        .await;
    let read = v["read"].as_str().unwrap();
    assert_eq!(v["skills"][0]["name"], "pdf-forms");
    let look = w.get(&format!("/skills/read/{read}/0")).await;
    assert_eq!(
        look["notes"],
        json!([
            { "about": "runs", "items": ["date"] },
            { "about": "tools", "items": ["Bash(python3 *)"] },
            { "about": "programs", "items": ["scripts/fill.py"] },
            { "about": "secrets", "items": [".env"] },
        ])
    );
    assert_eq!(look["leftOut"], json!([".DS_Store"]));
    let file = w
        .get(&format!(
            "/skills/read/{read}/0/file?path=scripts%2Ffill.py"
        ))
        .await;
    assert_eq!(file["text"], "print()");
    // Added under the name the person gives it, which is its command then.
    let body = json!({ "read": read, "name": "forms", "place": here() });
    w.ok("/skills", body).await;
    let v = w.get("/skills").await;
    assert_eq!(v["everywhere"][0]["skills"][0]["command"], "/forms");
    // Whole, for another computer; that one takes it as it is.
    let sent = w.get("/skills/files?level=everywhere&name=forms").await;
    let again = w
        .ok(
            "/skills/read",
            json!({ "from": "files", "files": sent["files"], "name": "forms" }),
        )
        .await;
    assert_eq!(again["skills"][0]["files"], 3);
    // What holds no skill says so.
    let none = json!({ "from": "files", "files": [{ "path": "a/b.txt", "data": b64("x") }] });
    let (s, v) = w.post("/skills/read", none).await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, "no_skill")
    );
}

#[tokio::test]
async fn where_a_skill_cannot_go_says_why() {
    let w = world().await;
    let read = w.written("notes").await;
    let add = |place: Value| json!({ "read": read, "name": "notes", "place": place });
    let data = w.st.auth.config_dir.clone().unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let project = |p: &Path| json!({ "level": "project", "project": p });
    for (place, why) in [
        (project(&w.home), "invalid_project"),
        (project(&w.home.join(".claude")), "invalid_project"),
        (project(&data), "invalid_project"),
        (project(&w.project.join("nowhere")), "invalid_project"),
        (
            json!({ "level": "project", "project": "shop" }),
            "invalid_project",
        ),
        (
            json!({ "level": "everywhere", "account": "acc_0123456789ab" }),
            "account_not_found",
        ),
        (session("../../x"), "invalid_session_id"),
        (
            session("2d3e4f5a-6b7c-4d8e-9f0a-1b2c3d4e5f6a"),
            "session_not_found",
        ),
        // It runs in a terminal: nothing reaches it alone.
        (session(RUNS), "session_elsewhere"),
    ] {
        let (s, v) = w.post("/skills", add(place.clone())).await;
        assert!(s.is_client_error(), "{place}: {v}");
        assert_eq!(code(&v), why, "{place}: {v}");
    }
    let v = w.get(&format!("/sessions/{RUNS}/skills")).await;
    assert_eq!(v["own"]["can"], false);
    assert!(v["own"]["why"]
        .as_str()
        .unwrap()
        .contains("outside Mother Claude"));
    for name in [
        "Notes",
        "a b",
        "a--b",
        "-a",
        "synced",
        "con",
        "",
        "anthropic-skills",
    ] {
        let mut b = add(here());
        b["name"] = json!(name);
        let (_, v) = w.post("/skills", b).await;
        assert_eq!(code(&v), "invalid_name", "{name}");
    }
    let (_, v) = w
        .post(
            "/skills",
            json!({ "read": "rd_no", "name": "a", "place": here() }),
        )
        .await;
    assert_eq!(code(&v), "read_gone");
    assert!(!w.everywhere().exists());
}

#[cfg(unix)]
#[tokio::test]
async fn links_are_never_written_through() {
    use std::os::unix::fs::symlink;
    let w = world().await;
    // A project whose .claude is somewhere else.
    let other = w.home.join("other");
    std::fs::create_dir_all(&other).unwrap();
    symlink(&other, w.project.join(".claude")).unwrap();
    let read = w.written("notes").await;
    let project = json!({ "level": "project", "project": w.project });
    let (_, v) = w
        .post(
            "/skills",
            json!({ "read": read, "name": "notes", "place": project }),
        )
        .await;
    assert_eq!(code(&v), "invalid_project", "{v}");
    assert!(std::fs::read_dir(&other).unwrap().next().is_none());

    // A skill that is a link: only the link goes, a copy of it is a copy.
    let real = w.home.join("agents/pdf");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("SKILL.md"), PDF).unwrap();
    std::fs::create_dir_all(w.everywhere()).unwrap();
    symlink("../../agents/pdf", w.everywhere().join("pdf")).unwrap();
    let v = w.get("/skills").await;
    let linked = v["everywhere"][0]["skills"][0]["linked"].as_str().unwrap();
    assert!(linked.ends_with("agents/pdf"), "{linked}");
    let look = w.get("/skills/skill?level=everywhere&name=pdf").await;
    let edit = json!({ "place": here(), "name": "pdf", "rev": look["rev"], "text": "x" });
    let (_, v) = w
        .as_(&w.st.auth.token, Method::PUT, "/skills/skill", edit)
        .await;
    assert_eq!(code(&v), "skill_linked");
    let mut to = json!({ "from": here(), "name": "pdf", "to": session(ENDED) });
    let (_, v) = w.post("/skills/move", to.clone()).await;
    assert_eq!(code(&v), "skill_linked");
    to["keep"] = json!(true);
    w.ok("/skills/move", to).await;
    let own = PathBuf::from(live::launch_dir(&w.st, ENDED).unwrap()).join("skills/pdf");
    assert!(own.symlink_metadata().unwrap().is_dir());
    w.ok("/skills/remove", json!({ "place": here(), "name": "pdf" }))
        .await;
    assert!(!w.everywhere().join("pdf").exists());
    assert_eq!(std::fs::read_to_string(real.join("SKILL.md")).unwrap(), PDF);
}

#[tokio::test]
async fn only_those_with_the_dangerous_right_change_skills() {
    let w = world().await;
    let read = w.written("notes").await;
    let done = w.add("draft", &here()).await;
    let from = "192.168.1.61".parse().unwrap();
    let (_, phone) = w.st.devices.issue("Phone", "ios", None, Ingress::Lan, from);
    let script = w.st.auth.script_token.clone();
    let changes = [
        ("/skills/read", json!({ "from": "github", "link": "a/b" })),
        (
            "/skills",
            json!({ "read": read, "name": "notes", "place": here() }),
        ),
        (
            "/skills/move",
            json!({ "from": here(), "name": "draft", "to": session(ENDED) }),
        ),
        (
            "/skills/remove",
            json!({ "place": here(), "name": "draft" }),
        ),
        ("/skills/undo", json!({ "change": done["change"] })),
    ];
    for token in [&phone, &script] {
        let (s, _) = w.as_(token, Method::GET, "/skills", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "they may look");
        for (path, body) in &changes {
            let (s, v) = w.as_(token, Method::POST, path, body.clone()).await;
            assert_eq!(
                (s, code(&v)),
                (StatusCode::FORBIDDEN, "dangerous_blocked"),
                "{path}"
            );
        }
        let load = format!("/sessions/{ENDED}/skills/load");
        let (s, _) = w.as_(token, Method::POST, &load, json!({})).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let (s, _) = w.as_("nobody", Method::GET, "/skills", Value::Null).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(has(&w.everywhere(), "draft"));
    // A move says where from, too.
    let keep = json!({ "from": here(), "name": "draft", "to": session(ENDED), "keep": true });
    w.ok("/skills/move", keep).await;
    let last = json!(w.st.devices.audit.recent(200)).to_string();
    assert!(last.contains("\"from\":\"everywhere\""), "{last}");
    // The log says what was changed, never where on the disk or its text.
    let log = json!(w.st.devices.audit.recent(50)).to_string();
    assert!(
        log.contains("skill.added") && log.contains("draft"),
        "{log}"
    );
    assert!(
        !log.contains("Take notes") && !log.contains(".claude"),
        "{log}"
    );
}

/// A repository on a GitHub of our own.
async fn github() -> String {
    use axum::extract::Path as At;
    use axum::response::{IntoResponse, Redirect, Response};
    async fn answer(At((owner, repo, reference)): At<(String, String, String)>) -> Response {
        match (owner.as_str(), repo.as_str(), reference.as_str()) {
            ("acme", "skills", "HEAD" | "feature/new") => tar(&reference).into_response(),
            // A tag with the branch's first name: it has no such folder.
            ("acme", "tagged", "feature") => tar("feature").into_response(),
            ("acme", "tagged", "feature/new") => tar("the branch").into_response(),
            ("acme", "old-name", _) => {
                Redirect::permanent("/acme/skills/tar.gz/HEAD").into_response()
            }
            ("acme", "away", _) => Redirect::permanent("http://127.0.0.1:9/x").into_response(),
            ("acme", "tired", _) => axum::http::StatusCode::TOO_MANY_REQUESTS.into_response(),
            _ => axum::http::StatusCode::NOT_FOUND.into_response(),
        }
    }
    fn tar(reference: &str) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        let docx = format!("---\nname: docx\ndescription: From {reference}\n---\nx\n");
        for (path, text) in [
            ("README.md", "x"),
            ("skills/pdf/SKILL.md", PDF),
            ("skills/docx/SKILL.md", &docx),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(text.len() as u64);
            h.set_mode(0o644);
            let at = format!("skills-abc/{path}");
            tar.append_data(&mut h, at, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }
    let route = axum::routing::get(answer);
    serve(axum::Router::new().route("/{owner}/{repo}/tar.gz/{*reference}", route)).await
}

#[tokio::test]
async fn a_github_link_offers_the_skills_behind_it() {
    let w = world().await;
    w.st.skills.read.use_github(&github().await);
    let read = |link: &str| json!({ "from": "github", "link": link });
    let names = |v: &Value| -> Vec<String> {
        let all = v["skills"].as_array().unwrap().iter();
        all.map(|s| s["name"].as_str().unwrap().to_string())
            .collect()
    };
    let v = w
        .ok("/skills/read", read("https://github.com/acme/skills"))
        .await;
    assert_eq!(names(&v), ["docx", "pdf"]);
    assert_eq!(v["skills"][1]["at"], "skills/pdf");
    // (A tag may have the first part of a branch's name.)
    let one = "https://github.com/acme/tagged/tree/feature/new/skills/docx";
    let v = w.ok("/skills/read", read(one)).await;
    assert_eq!(v["skills"][0]["description"], "From the branch");
    // One of them, on a branch with a `/` in its name.
    let one = "https://github.com/acme/skills/tree/feature/new/skills/docx";
    let v = w.ok("/skills/read", read(one)).await;
    assert_eq!(names(&v), ["docx"]);
    assert_eq!(v["skills"][0]["description"], "From feature/new");
    let v = w
        .ok("/skills/read", read("npx skills add acme/skills@pdf"))
        .await;
    assert_eq!(names(&v), ["pdf"]);
    let v = w.ok("/skills/read", read("acme/old-name")).await;
    assert_eq!(names(&v), ["docx", "pdf"], "it has another name now");
    w.ok(
        "/skills",
        json!({ "read": v["read"], "index": 1, "name": "pdf", "place": here() }),
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(w.everywhere().join("pdf/SKILL.md")).unwrap(),
        PDF
    );
    for (link, status, why) in [
        (
            "acme/nothing",
            StatusCode::NOT_FOUND,
            "repository_not_found",
        ),
        (
            "acme/tired",
            StatusCode::UNPROCESSABLE_ENTITY,
            "github_unreachable",
        ),
        (
            "acme/away",
            StatusCode::UNPROCESSABLE_ENTITY,
            "github_unreachable",
        ),
        (
            "https://example.com/a/b",
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_source",
        ),
        (
            "acme/skills/docs",
            StatusCode::UNPROCESSABLE_ENTITY,
            "no_skill",
        ),
    ] {
        let (s, v) = w.post("/skills/read", read(link)).await;
        assert_eq!((s, code(&v)), (status, why), "{link}: {v}");
    }
}

#[tokio::test]
async fn an_undo_makes_no_place_again_that_is_gone() {
    let w = world().await;
    let project = json!({ "level": "project", "project": w.project });
    w.add("notes", &project).await;
    let up = json!({ "from": project, "name": "notes", "to": here() });
    let up = w.ok("/skills/move", up).await;
    let away = w.project.with_file_name("renamed");
    std::fs::rename(&w.project, &away).unwrap();
    let change = json!({ "change": up["change"] });
    let (s, v) = w.post("/skills/undo", change.clone()).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "undo_gone"), "{v}");
    assert!(has(&w.everywhere(), "notes") && !w.project.exists());
    std::fs::rename(&away, &w.project).unwrap();
    w.ok("/skills/undo", change).await;
    assert!(has(&w.in_project(), "notes") && !has(&w.everywhere(), "notes"));

    // Nor a session's that was deleted — but the copy of one of its skills
    // goes without it.
    let own = w.add("draft", &session(ENDED)).await;
    let copy = json!({ "from": session(ENDED), "name": "draft", "to": here(), "keep": true });
    let copy = w.ok("/skills/move", copy).await;
    w.st.snapshot.write().await.sessions.clear();
    let (_, v) = w
        .post("/skills/undo", json!({ "change": own["change"] }))
        .await;
    assert_eq!(code(&v), "undo_gone", "{v}");
    w.ok("/skills/undo", json!({ "change": copy["change"] }))
        .await;
    assert!(!has(&w.everywhere(), "draft"));
}

/// Its sessions live in the Default's directory: that is where a skill for
/// every one of them goes, and whose it is.
#[tokio::test]
async fn a_token_accounts_sessions_have_the_defaults_skills() {
    let w = world().await;
    let work = w.st.accounts.add_token("Work", None, None).unwrap();
    w.st.accounts.remember_session(ENDED, &work.id);
    let default = json!({ "level": "everywhere", "account": "default" });
    let v = w.get(&format!("/sessions/{ENDED}/skills")).await;
    assert_eq!(v["everywhere"]["place"], default, "{v}");
    let its = json!({ "level": "everywhere", "account": work.id });
    let done = w.add("notes", &its).await;
    assert_eq!(done["place"], default);
    assert!(has(&w.everywhere(), "notes"));
}

#[tokio::test]
async fn a_skill_with_a_repository_of_its_own_is_copied_not_moved() {
    let w = world().await;
    let dir = w.everywhere().join("tool");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/config"), "x").unwrap();
    std::fs::write(dir.join("SKILL.md"), PDF).unwrap();
    let mut to = json!({ "from": here(), "name": "tool", "to": session(ENDED) });
    let (s, v) = w.post("/skills/move", to.clone()).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "skill_holds_more"));
    assert!(v["error"]["message"].as_str().unwrap().contains(".git"));
    assert!(dir.join(".git/config").is_file());
    to["keep"] = json!(true);
    w.ok("/skills/move", to).await;
    assert!(dir.join(".git/config").is_file(), "nothing left it");
}

#[tokio::test]
async fn a_worktree_reads_its_main_checkouts_skills_until_it_has_its_own() {
    let w = world().await;
    let repo = git2::Repository::open(&w.project).unwrap();
    let who = git2::Signature::now("t", "t@example.com").unwrap();
    let tree = repo
        .find_tree(repo.index().unwrap().write_tree().unwrap())
        .unwrap();
    repo.commit(Some("HEAD"), &who, &who, "one", &tree, &[])
        .unwrap();
    let there = w.home.join("work/shop-copy");
    repo.worktree("copy", &there, None).unwrap();
    let place = json!({ "level": "project", "project": there });
    w.add("notes", &place).await;
    assert!(has(&w.in_project(), "notes"), "the main checkout's");
    std::fs::create_dir_all(there.join(".claude/skills")).unwrap();
    w.add("other", &place).await;
    assert!(has(&there.join(".claude/skills"), "other"));
}
