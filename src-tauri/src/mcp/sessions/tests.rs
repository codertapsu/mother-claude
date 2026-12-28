//! The session tools' parts: the first line of a message, finding a session,
//! reading a transcript back, the card and the permission that answers it.

use std::time::Duration;

use serde_json::json;

use super::approve::{self, Action, Card};
use super::format::{self, Kind};
use super::target::{self, Me, Place, Reach, Target};
use crate::claude::model::{
    Assistant, PendingKind, PendingSource, RuleKind, RuleScope, UiEvent, UiKind, UiRole, UiTool,
};
use crate::pending::{self, Decision, Remember};
use crate::server::context::{ClientContext, Principal};

const ME: &str = "0f1e2d3c-4b5a-4968-8776-655443322110";
const OTHER: &str = "1a2b3c4d-5e6f-4a0b-8c1d-2e3f4a5b6c7d";
const THIRD: &str = "2b3c4d5e-6f70-4a1b-8c2d-3e4f5a6b7c8d";

fn me() -> Me {
    Me {
        session: ME.into(),
        name: "Docs writer".into(),
        folder: Some("/tmp/proj".into()),
        project: Some("/tmp/proj".into()),
        project_name: Some("proj".into()),
        computer: "Studio Mac".into(),
        assistant: None,
        api: false,
    }
}

fn peer() -> Place {
    Place::Peer {
        id: "b".repeat(64),
        name: "Office PC".into(),
    }
}

fn target(id: &str, place: Place, live: bool, at: i64) -> Target {
    Target {
        computer: place.name_for_tests(),
        place,
        id: id.into(),
        name: "Video dubbing".into(),
        project_name: "multilingual-dubbed-video".into(),
        cwd: "/tmp/video".into(),
        live,
        status: if live { "idle" } else { "ended" }.into(),
        last_activity_at: Some(at),
        ..Default::default()
    }
}

impl Place {
    fn name_for_tests(&self) -> String {
        match self {
            Place::Here => "Studio Mac".into(),
            Place::Peer { name, .. } => name.clone(),
        }
    }
}

fn state() -> crate::state::AppState {
    crate::state::Inner::new(
        crate::claude::ClaudeHome::with_base(std::env::temp_dir()),
        crate::state::ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        crate::server::auth::Auth::ephemeral(),
    )
}

fn desktop() -> ClientContext {
    let mut c = ClientContext::unknown();
    c.principal = Principal::Desktop;
    c
}

#[test]
fn the_first_line_says_who_it_is_from_and_how_to_answer() {
    let m = me();
    let line = format::attribution(&m, Kind::Message);
    assert!(line.starts_with("[Message from the session “Docs writer” (proj, on Studio Mac)"));
    assert!(line.contains(&format!("reply with session_send to {ME} on Studio Mac]")));
    let q = format::attribution(&m, Kind::Question);
    assert!(q.starts_with("[Question from the session"));
    assert!(q.contains("it waits for your answer"));
    let s = format::attribution(&m, Kind::Start);
    assert!(s.starts_with("[Started by the session"));
    let text = format::message(&m, Kind::Message, "  ship it \n");
    assert_eq!(text, format!("{line}\n\nship it"));
    // A name can't break the line or start a command (tmux refuses `!` and
    // `/` for a session's caller).
    let odd = Me {
        name: "a\nb\u{7}".into(),
        project_name: None,
        ..me()
    };
    let line = format::attribution(&odd, Kind::Message);
    assert!(
        !line.contains('\n') && line.contains("“ab” (on Studio Mac)"),
        "{line}"
    );
    assert!(!line.starts_with('!') && !line.starts_with('/'));
}

#[test]
fn a_session_is_named_by_its_id_a_prefix_or_its_exact_name() {
    assert!(target::names(OTHER, OTHER, None, ""));
    assert!(target::names(&OTHER.to_uppercase(), OTHER, None, ""));
    assert!(target::names("1a2b3c4d", OTHER, None, ""));
    assert!(target::names("1a2b3c", OTHER, None, ""));
    assert!(
        !target::names("1a2b3", OTHER, None, ""),
        "too short a prefix"
    );
    assert!(!target::names("2b3c4d", OTHER, None, ""), "not a prefix");
    assert!(target::names(
        " video DUBBING ",
        OTHER,
        Some("Video dubbing"),
        "x"
    ));
    assert!(target::names("x", OTHER, Some("Video dubbing"), "X"));
    assert!(!target::names("video", OTHER, Some("Video dubbing"), "x"));
}

#[test]
fn a_session_never_picks_itself_and_copies_are_told_apart() {
    let m = me();
    let err =
        target::choose(&m, ME, vec![target(ME, Place::Here, true, 1)], true, false).unwrap_err();
    assert_eq!(err.code, "self");
    let err = target::choose(&m, "nope", vec![], true, false).unwrap_err();
    assert_eq!(err.code, "not_found");

    // One conversation here (ended) and there (running): the running one.
    let here = target(OTHER, Place::Here, false, 5);
    let there = target(OTHER, peer(), true, 3);
    let t = target::choose(&m, OTHER, vec![here.clone(), there.clone()], true, false).unwrap();
    assert_eq!(t.place, peer());

    // Neither runs: a write must be told which; a read takes the newest.
    let there_ended = target(OTHER, peer(), false, 3);
    let err = target::choose(
        &m,
        OTHER,
        vec![here.clone(), there_ended.clone()],
        true,
        false,
    )
    .unwrap_err();
    assert_eq!(err.code, "ambiguous");
    assert!(err.message.contains("say which with computer"), "{err}");
    let t = target::choose(
        &m,
        OTHER,
        vec![here.clone(), there_ended.clone()],
        false,
        false,
    )
    .unwrap();
    assert_eq!(t.place, Place::Here);

    // The lease says it lives there now: there, even to write.
    let leased = Target {
        lives_on: Some("b".repeat(64)),
        ..here.clone()
    };
    let t = target::choose(&m, OTHER, vec![leased, there_ended], true, false).unwrap();
    assert_eq!(t.place, peer());

    // Two sessions with one name: named by id instead.
    let err = target::choose(
        &m,
        "Video dubbing",
        vec![here, target(THIRD, Place::Here, true, 9)],
        false,
        false,
    )
    .unwrap_err();
    assert_eq!(err.code, "ambiguous");
    assert!(err.message.contains(OTHER) && err.message.contains(THIRD));

    // The same conversation heard twice from one computer counts once.
    let t = target::choose(
        &m,
        OTHER,
        vec![
            target(OTHER, peer(), true, 1),
            target(OTHER, peer(), true, 2),
        ],
        true,
        true,
    )
    .unwrap();
    assert_eq!(t.place, peer());
}

#[test]
fn another_computers_summary_reads_back() {
    let v = json!({
        "id": OTHER, "name": "x", "title": "Video dubbing", "projectName": "multilingual-dubbed-video",
        "cwd": "D:\\development\\projects\\multilingual-dubbed-video", "live": true,
        "status": "working", "permissionMode": "default", "lastActivityAt": 7,
        "control": { "channel": "hooks" }
    });
    let t = target::from_value(&v, "m1", "DESKTOP").unwrap();
    assert_eq!(t.name, "Video dubbing");
    assert_eq!(t.reach, Reach::Hooks);
    assert!(t.busy());
    assert_eq!(t.computer, "DESKTOP");
    let mut ended = v.clone();
    ended["live"] = json!(false);
    assert_eq!(
        target::from_value(&ended, "m1", "D").unwrap().reach,
        Reach::Continue
    );
    assert!(target::from_value(&json!({"id": "../x"}), "m1", "D").is_none());
    let row = target::row(&t, None);
    assert_eq!(row["reach"], "hooks");
    assert_eq!(row["here"], false);
    assert!(row.get("waitingFor").is_none(), "nulls left out: {row}");

    // Paused there by hand: another session's message is refused (a pause
    // near a plan limit takes it, as before).
    assert!(!t.paused_by_hand);
    assert!(super::talk::paused_by_hand(&t).is_none());
    let mut paused = v.clone();
    paused["paused"] = json!({"pause": "up_1", "kind": "manual", "state": "paused", "since": 1});
    let t = target::from_value(&paused, "m1", "DESKTOP").unwrap();
    assert!(t.paused_by_hand);
    let e = super::talk::paused_by_hand(&t).unwrap();
    assert_eq!(e.code, "paused");
    assert!(
        e.message.contains("The user paused “Video dubbing”"),
        "{}",
        e.message
    );
    paused["paused"]["kind"] = json!("limit");
    assert!(
        !target::from_value(&paused, "m1", "D")
            .unwrap()
            .paused_by_hand
    );
}

fn ev(kind: UiKind, role: UiRole, text: &str) -> UiEvent {
    UiEvent {
        kind,
        role,
        text: Some(text.into()),
        ..Default::default()
    }
}

#[test]
fn a_read_counts_messages_and_keeps_the_tools_between_them() {
    let tool = UiEvent {
        kind: UiKind::Tool,
        tool: Some(UiTool {
            name: "Bash".into(),
            summary: "cargo test".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let events = vec![
        ev(UiKind::Prompt, UiRole::User, "first"),
        ev(UiKind::Text, UiRole::Assistant, "one"),
        tool.clone(),
        ev(UiKind::Thinking, UiRole::Assistant, "hidden"),
        ev(UiKind::Text, UiRole::Assistant, "two"),
        ev(UiKind::Prompt, UiRole::User, "second"),
        ev(UiKind::Text, UiRole::Assistant, "three"),
    ];
    let plain = format::lines(&events, false);
    assert_eq!(plain.len(), 5, "no thinking, no tools");
    let last = format::last_messages(&plain, 2);
    assert_eq!(last.len(), 2);
    assert!(last[0].contains("second") && last[1].contains("three"));
    let with_tools = format::lines(&events, true);
    let last = format::last_messages(&with_tools, 3);
    assert_eq!(last.len(), 3);
    let all = format::last_messages(&with_tools, 4);
    assert_eq!(all.len(), 5, "the tool between two messages comes along");
    assert!(all[1].contains("[tool Bash] cargo test"), "{all:?}");
    let t = target(OTHER, Place::Here, true, 0);
    let read = format::render(&t, &plain, 10, None);
    assert!(read.starts_with("Session “Video dubbing” (multilingual-dubbed-video, on Studio Mac)"));
    assert!(read.contains(&format!("Session id: {OTHER}")));
    assert!(read.ends_with("[assistant]\nthree"), "{read}");
    assert!(format::render(&t, &[], 3, None).ends_with("No messages yet."));
}

#[test]
fn an_answer_is_what_it_wrote_after_the_question() {
    let events = vec![
        ev(UiKind::Prompt, UiRole::User, "old"),
        ev(UiKind::Text, UiRole::Assistant, "old answer"),
        ev(
            UiKind::Prompt,
            UiRole::User,
            "[Question from …]\n\nwhat now?",
        ),
        ev(UiKind::Text, UiRole::Assistant, "Let me look."),
        ev(UiKind::Text, UiRole::Assistant, "Ship it."),
    ];
    let after = format::after_last_prompt(events);
    assert_eq!(after.len(), 2);
    assert_eq!(
        format::answer_of(&after).as_deref(),
        Some("Let me look.\n\nShip it.")
    );
    assert_eq!(format::answer_of(&[]), None);
    assert_eq!(format::keep_end("abcdef", 4), "…def");
    assert_eq!(format::keep_end("abc", 4), "abc");
}

fn send_card<'a>(m: &'a Me, t: &'a Target, dangerous: Option<String>) -> Card<'a> {
    Card {
        action: Action::Send,
        me: m,
        target: Some(t),
        to: t.assistant,
        computer: t.computer.clone(),
        machine: t.place.machine().map(str::to_string),
        folder: Some(t.cwd.clone()),
        project_name: Some(t.project_name.clone()),
        message: Some("ship the docs"),
        last: None,
        tools: false,
        dangerous,
        caller_unprompted: false,
    }
}

#[test]
fn the_card_names_the_action_and_offers_talking_to_sessions() {
    let m = me();
    let t = target(OTHER, Place::Here, true, 0);
    let item = approve::item(&send_card(&m, &t, None));
    assert_eq!(item.session_id, ME, "on the calling session");
    assert_eq!(item.source, PendingSource::Session);
    assert_eq!(item.kind, PendingKind::Permission);
    assert_eq!(item.tool_name.as_deref(), Some("session_send"));
    assert_eq!(item.title, "Message the session “Video dubbing”");
    assert!(!item.dangerous);
    let input = item.input.clone().unwrap();
    assert_eq!(input["action"], "send");
    assert_eq!(input["session"], OTHER);
    assert_eq!(input["message"], "ship the docs");
    assert_eq!(
        input["project"], "/tmp/proj",
        "the asking session's project"
    );
    assert_eq!(input["here"], true);
    assert!(input.get("machine").is_none());
    let offer = item.grant.unwrap();
    assert_eq!(offer.kind, RuleKind::Sessions);
    assert_eq!(offer.session, ME);
    assert_eq!(offer.project.as_deref(), Some("/tmp/proj"));
    assert!(offer.blocked.is_none() && offer.machine.is_none() && offer.patterns.is_none());
    assert!(!offer.ungated);
    // *These two sessions*: one on this computer.
    let with = offer.with.unwrap();
    assert_eq!(
        (with.id.as_str(), with.name.as_str()),
        (OTHER, "Video dubbing")
    );
    assert!(!with.ungated);

    // The caller runs without permission prompts: what comes back is
    // dangerous, so *these two* says so.
    let mut c = send_card(&m, &t, None);
    c.caller_unprompted = true;
    let offer = approve::item(&c).grant.unwrap();
    assert!(!offer.ungated && offer.with.unwrap().ungated);

    let there = target(OTHER, peer(), true, 0);
    let item = approve::item(&send_card(&m, &there, Some("it bypasses".into())));
    assert_eq!(
        item.title,
        "Message the session “Video dubbing” on Office PC"
    );
    assert!(item.dangerous);
    assert_eq!(item.dangerous_reason.as_deref(), Some("it bypasses"));
    let offer = item.grant.unwrap();
    assert!(offer.blocked.is_none(), "remembered, saying so");
    assert!(offer.ungated);
    assert!(offer.with.is_none(), "another computer's session");
}

async fn waiting_card(st: &crate::state::AppState) -> crate::claude::model::PendingItem {
    for _ in 0..200 {
        if let Some(i) = st
            .pending
            .list(ME)
            .into_iter()
            .find(|i| i.source == PendingSource::Session)
        {
            return i;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no card came");
}

#[tokio::test]
async fn a_card_waits_for_a_person_and_a_saved_permission_answers_the_next() {
    let st = state();
    let m = me();
    let t = target(OTHER, Place::Here, true, 0);

    // A card, allowed with "for this session".
    let task = {
        let (st, m, t) = (st.clone(), m.clone(), t.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &t, None)).await })
    };
    let card = waiting_card(&st).await;
    let allow = Decision {
        remember: Some(Remember {
            scope: RuleScope::Session,
            patterns: Vec::new(),
            never: false,
        }),
        ..Decision::allow()
    };
    pending::respond(&st, ME, &card.id, allow, &desktop())
        .await
        .unwrap();
    let allowed = task.await.unwrap().unwrap();
    assert!(allowed.rule.is_none() && !allowed.dangerous);
    let (rules, _) = st.rules.list();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].kind, RuleKind::Sessions);
    assert_eq!(rules[0].scope, RuleScope::Session);
    assert!(rules[0].machine.is_none() && rules[0].tool.is_none());

    // The next one: no card.
    let allowed = approve::approve(&st, send_card(&m, &t, None))
        .await
        .unwrap();
    assert_eq!(allowed.rule.as_deref(), Some(rules[0].id.as_str()));
    assert_eq!(
        allowed.by.as_deref(),
        Some("your permission (talking to other sessions from this session)")
    );
    assert!(st.pending.list(ME).is_empty());

    // A dangerous one asks all the same; denied, it says so.
    let task = {
        let (st, m, t) = (st.clone(), m.clone(), t.clone());
        tokio::spawn(async move {
            approve::approve(&st, send_card(&m, &t, Some("bypasses".into()))).await
        })
    };
    let card = waiting_card(&st).await;
    assert!(card.dangerous);
    pending::respond(
        &st,
        ME,
        &card.id,
        Decision::deny(Some("not now".into())),
        &desktop(),
    )
    .await
    .unwrap();
    let err = task.await.unwrap().unwrap_err();
    assert_eq!(err.code, "denied");
    assert!(err.message.contains("not now"), "{err}");
}

#[tokio::test]
async fn a_permission_saved_for_the_project_settles_the_cards_still_waiting() {
    let st = state();
    let m = me();
    let a = target(OTHER, Place::Here, true, 0);
    let b = target(THIRD, Place::Here, true, 0);
    let first = {
        let (st, m, a) = (st.clone(), m.clone(), a.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &a, None)).await })
    };
    let card = waiting_card(&st).await;
    let second = {
        let (st, m, b) = (st.clone(), m.clone(), b.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &b, None)).await })
    };
    for _ in 0..200 {
        if st.pending.list(ME).len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(st.pending.list(ME).len(), 2);
    let allow = Decision {
        remember: Some(Remember {
            scope: RuleScope::Project,
            patterns: Vec::new(),
            never: false,
        }),
        ..Decision::allow()
    };
    pending::respond(&st, ME, &card.id, allow, &desktop())
        .await
        .unwrap();
    assert!(first.await.unwrap().is_ok());
    assert!(second.await.unwrap().is_ok(), "the other card is covered");
    let (rules, _) = st.rules.list();
    assert_eq!(rules[0].scope, RuleScope::Project);
    assert_eq!(
        crate::pending::rules::describe(&rules[0]),
        "talking to other sessions from proj"
    );
}

#[test]
fn between_claude_and_chatgpt_the_card_says_whose_words_go_where() {
    let chatgpt = Some(Assistant::ChatGpt);
    let claude = me();
    let gpt = Me {
        name: "Launch post".into(),
        assistant: chatgpt,
        ..me()
    };
    let post = Target {
        assistant: chatgpt,
        name: "Launch post".into(),
        ..target(OTHER, Place::Here, true, 0)
    };
    let work = target(OTHER, Place::Here, true, 0);
    let card = |me, t, action| {
        let c = Card {
            action,
            ..send_card(me, t, None)
        };
        let item = approve::item(&c);
        (
            item.title,
            item.detail.unwrap(),
            item.grant.unwrap().crossing,
        )
    };
    let to_openai = "It goes to ChatGPT (OpenAI). “Docs writer” ";
    let said = "What Claude says there goes to ChatGPT (OpenAI). “Launch post” ";
    let back = "What ChatGPT says goes to Claude (Anthropic). ";
    // Reading takes the person's own words along, not only the assistant's.
    let read_out = "What was said there goes to ChatGPT (OpenAI). “Launch post” ";
    let read_back = "What was said there goes to Claude (Anthropic). “Docs writer” ";
    for (me, t, action, title, detail) in [
        (
            &claude,
            &post,
            Action::Send,
            "Message the ChatGPT conversation “Launch post”",
            to_openai,
        ),
        (
            &claude,
            &post,
            Action::Ask,
            "Ask the ChatGPT conversation “Launch post”",
            to_openai,
        ),
        (
            &claude,
            &post,
            Action::Read,
            "Read the ChatGPT conversation “Launch post”",
            read_back,
        ),
        (
            &gpt,
            &work,
            Action::Read,
            "Read the session “Video dubbing”",
            read_out,
        ),
        (
            &gpt,
            &work,
            Action::Ask,
            "Ask the session “Video dubbing”",
            said,
        ),
        (
            &gpt,
            &work,
            Action::Send,
            "Message the session “Video dubbing”",
            back,
        ),
    ] {
        let (says, more, crossing) = card(me, t, action);
        assert_eq!(says, title);
        assert!(more.starts_with(detail), "{more}");
        assert!(crossing, "remembered saying so");
    }
    // Two of one kind: as ever.
    let (_, detail, crossing) = card(&gpt, &post, Action::Send);
    assert!(detail.starts_with("“Launch post” sends: ") && !crossing);
    // What the tools returned goes along only when the card says so.
    let read = |tools| {
        let item = approve::item(&Card {
            action: Action::Read,
            last: Some(5),
            tools,
            ..send_card(&gpt, &work, None)
        });
        (item.detail.unwrap(), item.input.unwrap())
    };
    let (detail, input) = read(true);
    assert!(
        detail.ends_with("its last 5 messages, with what its tools did and returned."),
        "{detail}"
    );
    assert_eq!(input["tools"], true);
    let (detail, input) = read(false);
    assert!(detail.ends_with("its last 5 messages."), "{detail}");
    assert!(input.get("tools").is_none());

    // The list is asked about for ChatGPT only (the tool), and says why.
    let c = Card::list(&gpt);
    assert!(c.crosses());
    let item = approve::item(&c);
    assert_eq!(item.tool_name.as_deref(), Some("session_list"));
    assert!(item
        .detail
        .unwrap()
        .starts_with("Their names go to ChatGPT (OpenAI)."));
}

#[tokio::test]
async fn a_permission_covers_what_crosses_only_when_it_says_so() {
    let st = state();
    st.rules.add(crate::pending::rules::sessions_everywhere(
        true, false, "Mac",
    ));
    let m = me();
    let t = Target {
        assistant: Some(Assistant::ChatGpt),
        ..target(OTHER, Place::Here, true, 0)
    };
    let task = {
        let (st, m, t) = (st.clone(), m.clone(), t.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &t, None)).await })
    };
    let card = waiting_card(&st).await;
    // Nor does one that is saved while the card waits answer it.
    let rule = st.rules.list().0[0].clone();
    pending::settle_covered(&st, &rule).await;
    assert_eq!(waiting_card(&st).await.id, card.id);
    // Remembered for this session: said on the permission, and the next one
    // asks nothing.
    pending::respond(
        &st,
        ME,
        &card.id,
        remember(RuleScope::Session, &[]),
        &desktop(),
    )
    .await
    .unwrap();
    assert!(task.await.unwrap().unwrap().rule.is_none());
    let allowed = approve::approve(&st, send_card(&m, &t, None))
        .await
        .unwrap();
    assert!(allowed
        .by
        .unwrap()
        .ends_with("from this session, also between Claude and ChatGPT)"));
    // Between two of Claude's any of them answers, as ever.
    let t = target(OTHER, Place::Here, true, 0);
    let allowed = approve::approve(&st, send_card(&m, &t, None)).await;
    assert!(allowed.unwrap().rule.is_some());
}

#[test]
fn chatgpt_is_not_told_which_sessions_a_word_could_mean() {
    let two = || {
        vec![
            target(OTHER, Place::Here, true, 0),
            target(THIRD, peer(), true, 0),
        ]
    };
    let why = |me: &Me| {
        let e = me.hears(target::choose(me, "video", two(), true, false).unwrap_err());
        assert_eq!(e.code, "ambiguous");
        e.message
    };
    assert!(why(&me()).contains(OTHER) && why(&me()).contains("Office PC"));
    let gpt = Me {
        assistant: Some(Assistant::ChatGpt),
        ..me()
    };
    let said = why(&gpt);
    assert!(
        !said.contains(OTHER) && !said.contains("Office PC"),
        "{said}"
    );
    // Nor what else an error from before the user is asked could name.
    let paused = Target {
        paused_by_hand: true,
        ..target(OTHER, peer(), true, 0)
    };
    let e = super::talk::paused_by_hand(&paused).unwrap();
    assert!(e.message.contains("Video dubbing"));
    let heard = gpt.hears(e);
    assert_eq!(heard.code, "paused");
    assert!(!heard.message.contains("Video dubbing"));
    let offline = || crate::mcp::ToolError::new("not_allowed", "Office PC is offline.");
    assert!(!gpt.hears(offline()).message.contains("Office PC"));
    assert_eq!(me().hears(offline()).message, "Office PC is offline.");
}

#[tokio::test]
async fn the_client_of_an_api_server_never_gets_the_users_chatgpt() {
    let st = state();
    let api = Me { api: true, ..me() };
    let start = super::talk::StartArgs {
        folder: Some("/tmp".into()),
        project: None,
        computer: None,
        assistant: Some(Assistant::ChatGpt),
        prompt: "hi".into(),
        model: None,
        wait: false,
        timeout: Duration::from_secs(1),
    };
    let e = super::talk::start(&st, &api, start).await.unwrap_err();
    assert_eq!(e.code, "not_supported");
    assert!(st.pending.all().is_empty(), "nobody is asked");
    assert!(me().may_use_chatgpt().is_ok());
}

#[test]
fn a_turn_is_counted_before_a_message_or_after_it() {
    let turns = super::Turns::default();
    let end = |text: &str, left: &[&str]| super::TurnEnd {
        count: turns.over("s"),
        text: Some(text.into()),
        left: left.iter().map(|l| l.to_string()).collect(),
        ..Default::default()
    };
    let answer = |at: u64, message: Option<&str>| {
        let end = turns.after("s", at, message)?;
        end.text
    };
    // One was over when the message went in, though how is told later.
    let old = end("old", &[]);
    let at = turns.count("s");
    turns.note("s", old);
    assert_eq!(answer(at, Some("a")), None);
    // The next left it waiting: the one after that answers it.
    turns.note("s", end("not yet", &["a"]));
    assert_eq!(answer(at, Some("a")), None);
    // Another's message still waits then: it is not that one's answer.
    turns.note("s", end("this", &["b"]));
    turns.note("s", end("for b", &[]));
    assert_eq!(answer(at, Some("a")).as_deref(), Some("this"));
    assert_eq!(answer(at, Some("b")).as_deref(), Some("not yet"));
    let late = turns.count("s") - 2;
    assert_eq!(answer(late, Some("b")).as_deref(), Some("for b"));
    // Without a message to go by: the first that left nobody waiting.
    assert_eq!(answer(at, None).as_deref(), Some("for b"));
    // One turn answered both, one after the other.
    let at = turns.count("s");
    let mut both = end("for d", &[]);
    both.earlier.insert("c".into(), "for c".into());
    both.is_error = true;
    turns.note("s", both);
    assert_eq!(answer(at, Some("c")).as_deref(), Some("for c"));
    assert_eq!(answer(at, Some("d")).as_deref(), Some("for d"));
    let error = |message: &str| turns.after("s", at, Some(message)).unwrap().is_error;
    assert_eq!((error("c"), error("d")), (false, true));
}

#[test]
fn a_message_nobody_read_is_remembered_for_who_asked() {
    use super::{Gone, TURNS_KEPT};
    let turns = super::Turns::default();
    assert_eq!(turns.why_gone("s", "a"), None);
    turns.gone("s", "a", Gone::TakenBack);
    turns.gone("s", "b", Gone::Held);
    let why = |m: &str| turns.why_gone("s", m);
    assert_eq!(why("a"), Some(Gone::TakenBack));
    assert_eq!((why("b"), why("c")), (Some(Gone::Held), None));
    assert_eq!(
        (turns.count("s"), turns.over("s")),
        (0, 1),
        "no turn of its"
    );
    // The newest of a session's, and the newest sessions.
    for n in 0..super::GONE_KEPT {
        turns.gone("s", &n.to_string(), Gone::TakenBack);
    }
    assert_eq!((why("b"), why("0")), (None, Some(Gone::TakenBack)));
    std::thread::sleep(Duration::from_millis(5));
    for n in 0..TURNS_KEPT {
        turns.over(&format!("s{n}"));
    }
    assert_eq!((turns.count("s"), turns.count("s0")), (0, 1));
}

#[test]
fn chatgpt_hears_names_never_where_things_are() {
    let chatgpt = Some(Assistant::ChatGpt);
    let t = target(OTHER, Place::Here, true, 0);
    assert_eq!(target::row(&t, None)["folder"], "/tmp/video");
    let row = target::row(&t, chatgpt);
    assert!(row.get("folder").is_none(), "{row}");
    assert_eq!(row["project"], "multilingual-dubbed-video");
    assert!(format::header(&t, None).contains("\nFolder: /tmp/video\n"));
    let header = format::header(&t, chatgpt);
    assert!(!header.contains("/tmp/video"), "{header}");
    assert!(header.ends_with(&format!("\nSession id: {OTHER}")));
    // Its own messages say who they are from.
    let gpt = Me {
        assistant: chatgpt,
        ..me()
    };
    let line = format::attribution(&gpt, Kind::Question);
    assert!(
        line.starts_with("[Question from the ChatGPT conversation “Docs writer” (proj,"),
        "{line}"
    );
}

#[test]
fn every_tool_is_registered_with_a_schema() {
    let r = crate::mcp::registry();
    for name in [
        "session_list",
        "session_read",
        "session_send",
        "session_ask",
        "session_start",
    ] {
        let t = r.get(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(t.def.input_schema["type"], "object", "{name}");
        assert!(t.def.description.len() > 80, "{name}");
    }
    assert!(r.get("session_list").unwrap().limit.is_some(), "it may ask");
    assert!(r.get("session_ask").unwrap().limit.unwrap() > Duration::from_secs(30 * 60));
}

#[tokio::test]
async fn tools_need_to_know_who_calls_them() {
    let st = state();
    let r = crate::mcp::registry();
    let ctx = crate::mcp::ToolCtx {
        state: st.clone(),
        caller: crate::mcp::Caller::default(),
    };
    let out = r
        .call(
            "session_send",
            ctx.clone(),
            json!({ "session": OTHER, "message": "hi" }),
        )
        .await
        .unwrap();
    assert!(out.is_error);
    let out = r
        .call("session_send", ctx.clone(), json!({ "session": OTHER }))
        .await
        .unwrap();
    assert!(out.is_error, "no message");
    // Listing works without knowing the caller.
    let out = r.call("session_list", ctx, json!({})).await.unwrap();
    assert!(!out.is_error, "{out:?}");
    assert!(out.structured_content.unwrap()["sessions"].is_array());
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

fn phone() -> ClientContext {
    let mut c = ClientContext::unknown();
    c.principal = Principal::Device {
        id: "d1".into(),
        allow_dangerous: false,
    };
    c
}

#[tokio::test]
async fn a_card_for_a_session_without_prompts_is_remembered_saying_so() {
    let st = state();
    let m = me();
    let t = target(OTHER, Place::Here, true, 0);
    let bypass = || Some("“Video dubbing” runs without permission prompts".to_string());

    // A plain permission does not cover it.
    st.rules.add(crate::pending::rules::sessions_everywhere(
        false, false, "Mac",
    ));
    let task = {
        let (st, m, t) = (st.clone(), m.clone(), t.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &t, bypass())).await })
    };
    let card = waiting_card(&st).await;
    assert!(card.dangerous);
    let offer = card.grant.clone().unwrap();
    assert!(offer.ungated && offer.blocked.is_none());
    // Someone without the dangerous right can't keep it, even for this
    // session; this computer can.
    let refused = pending::respond(
        &st,
        ME,
        &card.id,
        remember(RuleScope::Session, &[]),
        &phone(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(refused, pending::RespondError::Forbidden(_)),
        "{refused:?}"
    );
    pending::respond(
        &st,
        ME,
        &card.id,
        remember(RuleScope::Session, &[]),
        &desktop(),
    )
    .await
    .unwrap();
    let allowed = task.await.unwrap().unwrap();
    assert!(allowed.dangerous, "allowed with the dangerous right");
    let kept = st
        .rules
        .list()
        .0
        .into_iter()
        .find(|r| r.scope == RuleScope::Session)
        .unwrap();
    assert!(kept.ungated);

    // The next one asks nothing, and its delivery carries that right.
    let allowed = approve::approve(&st, send_card(&m, &t, bypass()))
        .await
        .unwrap();
    assert_eq!(allowed.rule.as_deref(), Some(kept.id.as_str()));
    assert!(allowed.dangerous);
    assert!(allowed
        .by
        .unwrap()
        .contains("even to sessions without permission prompts"));
    assert!(st.pending.list(ME).is_empty());
}

#[tokio::test]
async fn these_two_sessions_talk_both_ways_without_asking() {
    let st = state();
    let m = me();
    let t = target(OTHER, Place::Here, true, 0);
    let task = {
        let (st, m, t) = (st.clone(), m.clone(), t.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &t, None)).await })
    };
    let card = waiting_card(&st).await;
    pending::respond(
        &st,
        ME,
        &card.id,
        remember(RuleScope::Session, &[OTHER]),
        &phone(),
    )
    .await
    .unwrap();
    assert!(task.await.unwrap().is_ok());
    let (rules, _) = st.rules.list();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].patterns, [OTHER]);
    assert_eq!(rules[0].with_name, "Video dubbing");

    // The other one reads this one back: no card.
    let other = Me {
        session: OTHER.into(),
        name: "Video dubbing".into(),
        folder: Some("/tmp/video".into()),
        project: Some("/tmp/video".into()),
        project_name: Some("video".into()),
        computer: "Studio Mac".into(),
        assistant: None,
        api: false,
    };
    let mine = Target {
        id: ME.into(),
        name: "Docs writer".into(),
        ..target(ME, Place::Here, true, 0)
    };
    let read = Card {
        action: Action::Read,
        last: Some(10),
        message: None,
        ..send_card(&other, &mine, None)
    };
    let allowed = approve::approve(&st, read).await.unwrap();
    assert_eq!(allowed.rule.as_deref(), Some(rules[0].id.as_str()));
    assert_eq!(
        allowed.by.as_deref(),
        Some("your permission (talking between “Docs writer” and “Video dubbing”)")
    );

    // A third session still asks.
    let third = target(THIRD, Place::Here, true, 0);
    let task = {
        let (st, m) = (st.clone(), m.clone());
        tokio::spawn(async move { approve::approve(&st, send_card(&m, &third, None)).await })
    };
    let card = waiting_card(&st).await;
    assert_eq!(card.input.as_ref().unwrap()["session"], THIRD);
    pending::respond(&st, ME, &card.id, Decision::deny(None), &desktop())
        .await
        .unwrap();
    assert!(task.await.unwrap().is_err());

    // These two, when one runs without permission prompts: only with the
    // dangerous right, saying so.
    let task = {
        let (st, m) = (st.clone(), m.clone());
        let t = target(THIRD, Place::Here, true, 0);
        tokio::spawn(async move {
            let mut c = send_card(&m, &t, None);
            c.caller_unprompted = true;
            approve::approve(&st, c).await
        })
    };
    let card = waiting_card(&st).await;
    assert!(!card.dangerous);
    let refused = pending::respond(
        &st,
        ME,
        &card.id,
        remember(RuleScope::Session, &[THIRD]),
        &phone(),
    )
    .await
    .unwrap_err();
    assert!(matches!(refused, pending::RespondError::Forbidden(_)));
    pending::respond(
        &st,
        ME,
        &card.id,
        remember(RuleScope::Session, &[THIRD]),
        &desktop(),
    )
    .await
    .unwrap();
    assert!(task.await.unwrap().is_ok());
    assert!(st
        .rules
        .list()
        .0
        .iter()
        .any(|r| r.patterns == [THIRD] && r.ungated));
}
