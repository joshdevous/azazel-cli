//! The review after a prompt: saves memories on the `review` role, writes nothing into the
//! session, and shares the lead's cache when it runs on the lead's model.

use std::time::{Duration, Instant};

use crate::cache::Client;
use crate::common::text;
use serde_json::{Value, json};

fn three_calls() -> Value {
    json!({ "reply": { "tool_calls": [
        { "id": "c1", "name": "read", "input": { "path": "a.txt" } },
        { "id": "c2", "name": "read", "input": { "path": "a.txt" } },
        { "id": "c3", "name": "ls", "input": { "path": "." } },
    ] } })
}

fn memories(client: &Client) -> String {
    let output = std::process::Command::new(assert_cmd::cargo::cargo_bin("azazel"))
        .env("AZAZEL_HOME", client.dir.path().join("home"))
        .args(["--cwd"])
        .arg(client.project())
        .args(["memory", "list"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn wait_for_memory(client: &Client, wanted: &str) {
    let start = Instant::now();
    while !memories(client).contains(wanted) {
        assert!(start.elapsed() < Duration::from_secs(60), "no memory `{wanted}`");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn review_args<'a>(role: &'a str) -> [&'a str; 6] {
    [
        "--set",
        "review.enabled=true",
        "--set",
        "session.auto_name=false",
        "--set",
        role,
    ]
}

#[test]
fn a_review_saves_a_memory_leaves_the_session_alone_and_never_runs_twice_at_once() {
    let review = json!({ "reply": { "text":
        "{\"memories\": [{\"text\": \"Releases are tagged from main\", \"kind\": \"convention\", \"scope\": \"project\"}], \"skills\": []}" } });
    let script = json!({
        "lead": [three_calls(), text("done"), text("again")],
        "review": [review],
    });
    let mut client = Client::start_with(
        &script,
        &review_args("roles.review=[\"mock/review\"]"),
        false,
        |project| {
            std::fs::write(project.join("a.txt"), "x").unwrap();
        },
    );
    client.prompt("look around");
    wait_for_memory(&client, "Releases are tagged from main");
    // A second prompt with fewer calls than the minimum starts no review: the queue has one step.
    client.prompt("thanks");
    let sessions = client.dir.path().join("home").join("projects");
    let mut files = vec![sessions];
    let mut session_text = String::new();
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(&path).unwrap().flatten().map(|e| e.path()));
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            session_text.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
    assert!(session_text.contains("look around"));
    assert!(
        !session_text.contains("Releases are tagged"),
        "the review reached the session file"
    );
    assert!(!session_text.contains("review the work of a coding agent"));
    assert_eq!(client.requests().len(), 4, "lead x3 and one review");
}

#[test]
fn a_review_on_the_leads_model_starts_with_the_leads_messages() {
    let script = json!({ "lead": [
        three_calls(),
        text("done"),
        text("{\"memories\": [], \"skills\": []}"),
    ] });
    let mut client = Client::start_with(
        &script,
        &review_args("roles.review=[\"mock/lead\"]"),
        false,
        |project| {
            std::fs::write(project.join("a.txt"), "x").unwrap();
        },
    );
    client.prompt("look around");
    let start = Instant::now();
    while client.requests().len() < 3 {
        assert!(start.elapsed() < Duration::from_secs(60), "no review request");
        std::thread::sleep(Duration::from_millis(200));
    }
    let requests = client.requests();
    let last_lead = requests[1]["messages"].as_array().unwrap();
    let review = requests[2]["messages"].as_array().unwrap();
    assert!(review.len() > last_lead.len());
    assert_eq!(&review[..last_lead.len()], last_lead.as_slice());
    assert_eq!(requests[2]["tools"], requests[1]["tools"]);
}
