//! What each computer has (docs/MACHINES.md "What each computer has").

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::machines::resources::Program;
use mother_claude_lib::machines::{self, resources::CAPABILITY};
use mother_claude_lib::orchestration::host::{HostSample, GIB};
use mother_claude_lib::server::ws::ServerEvent;
use serde_json::{json, Value};

use crate::two::{machine, pair, Machine};

/// `m` has these programs, and so many gigabytes of its memory free.
pub fn has(m: &Machine, programs: &[&str], free: u64) {
    m.st.scheduler.host.set(HostSample {
        sampled_at: 1,
        total_memory: 64 * GIB,
        available_memory: free * GIB,
        cpus: 16,
        busy: Some(12.0),
        ..Default::default()
    });
    m.st.machines.resources.use_programs(
        programs
            .iter()
            .map(|p| Program {
                name: p.to_string(),
                label: p.to_string(),
                version: Some("9.8.7".into()),
                ..Default::default()
            })
            .collect(),
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_says_what_it_has_to_the_ones_that_may_see_it() {
    let lookup = MemoryLookup::new();
    let (a, b) = (machine(&lookup).await, machine(&lookup).await);
    has(&a, &["git"], 8);
    has(&b, &["git", "docker"], 40);
    let mut told = a.st.bus.subscribe();
    pair(&a, &b, &["view"]).await;

    let v = a.get("/machines/resources").await;
    assert_eq!(v["here"]["has"]["room"]["freeMemory"], 8 * GIB);
    assert_eq!(v["here"]["machine"], json!(a.id()));
    let there = &v["machines"][0];
    assert_eq!(there["machine"], json!(b.id()), "{v:#}");
    assert_eq!(there["has"]["room"]["freeMemory"], 40 * GIB, "{v:#}");
    assert_eq!(there["has"]["programs"][1]["name"], "docker");
    assert_eq!(there["has"]["chatgpt"]["state"], "missing");
    assert!(there.get("silent").is_none(), "{v:#}");
    assert!(there["heardAt"].is_i64());
    // The dashboards hear that there is something new to show.
    let mut heard = false;
    while let Ok(m) = told.try_recv() {
        heard |= matches!(&*m, ServerEvent::Machines { what } if what == "resources");
    }
    assert!(heard);
    // Memory only: nothing of it is on this computer's disk.
    a.never_wrote("docker");

    // Only how busy it is moves within seconds; asked again after twenty.
    has(&b, &["git"], 1);
    let v = a.get("/machines/resources").await;
    assert_eq!(v["machines"][0]["has"]["room"]["freeMemory"], 40 * GIB);

    // Without the permission to see it: not even what it said before.
    b.allows(&a, &["run"]).await;
    a.wait("/machines/resources", "nothing of it", |v| {
        let m = &v["machines"][0];
        m["silent"] == "notAllowed" && m.get("has").is_none()
    })
    .await;
    b.allows(&a, &["view"]).await;
    a.wait("/machines/resources", "all of it again", |v| {
        v["machines"][0]["has"]["programs"]
            == json!([{ "name": "git", "label": "git", "version": "9.8.7" }])
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_that_cannot_say_it_is_named_with_the_reason() {
    let lookup = MemoryLookup::new();
    let (a, b) = (machine(&lookup).await, machine(&lookup).await);
    has(&b, &["git"], 40);
    // Computers is off there: nothing is said, and why. (What it said while
    // they were paired is forgotten first, however late that came.)
    pair(&a, &b, &["view"]).await;
    b.st.machines.store_write(|f| f.enabled = false);
    let reason = |v: &Value| v["machines"][0]["silent"].clone();
    let mut v = Value::Null;
    for _ in 0..200 {
        a.st.machines.resources.peers.forget(&b.id());
        v = a.get("/machines/resources").await;
        if reason(&v) == "offThere" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(reason(&v), "offThere", "{v:#}");
    b.st.machines.store_write(|f| f.enabled = true);
    let v = a.get("/machines/resources").await;
    assert_eq!(reason(&v), Value::Null, "{v:#}");

    // Off here: nobody is asked, and what is known stays to be shown.
    a.st.machines.store_write(|f| f.enabled = false);
    assert_eq!(reason(&a.get("/machines/resources").await), "offHere");
    a.st.machines.store_write(|f| f.enabled = true);

    // An older Mother Claude there does not know the question.
    let older = machines::protocol::CAPABILITIES
        .iter()
        .filter(|c| **c != CAPABILITY)
        .map(|c| c.to_string())
        .collect();
    b.st.machines.advertise_capabilities(Some(older));
    machines::greet(b.st.clone(), a.id(), machines::machine_info(&a.st).key).await;
    let v = a.get("/machines/resources").await;
    assert_eq!(reason(&v), "update", "{v:#}");
    let peers = a.get("/machines").await;
    assert_eq!(peers["peers"][0]["skew"]["lacks"], json!([CAPABILITY]));

    // Unpaired: forgotten.
    let (s, _) = a
        .call("DELETE", &format!("/machines/{}", b.id()), None)
        .await;
    assert!(s.is_success());
    assert!(a.st.machines.resources.peers.last(&b.id()).is_none());
    assert_eq!(a.get("/machines/resources").await["machines"], json!([]));
}
