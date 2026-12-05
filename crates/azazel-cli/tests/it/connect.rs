#![cfg(feature = "serve")]

//! `azazel connect` against a real `azazel serve`: the PC is a second sandbox home, the server's
//! sessions write and run commands there, inside the folder the PC shares and at the level it allows.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::common::lines_of;

const LIMIT: Duration = Duration::from_secs(60);
const USER: &str = "owner";
const PASSWORD: &str = "correct horse battery";

fn toml_string(path: &Path) -> String {
    format!(
        "\"{}\"",
        path.display().to_string().replace(std::path::MAIN_SEPARATOR, "/")
    )
}

fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < LIMIT, "{what} never happened");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A server home with its workspaces, and a PC home with the folder it shares.
struct World {
    dir: tempfile::TempDir,
}

struct Server {
    child: Child,
    port: u16,
    token: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        crate::common::stop_background_hosts(&self.dir.path().join("server"));
    }
}

impl World {
    fn new(allow: &str) -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for sub in [
            "server/project/.azazel",
            "pc/cwd/.azazel",
            "pc/shared",
            "server/workspaces",
        ] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        std::fs::create_dir_all(root.join("pc/home")).unwrap();
        std::fs::write(
            root.join("pc/home/config.toml"),
            format!(
                "[connect]\nfolders = [{}]\nallow = \"{allow}\"\nname = \"testpc\"\n",
                toml_string(&root.join("pc/shared"))
            ),
        )
        .unwrap();
        World { dir }
    }

    fn requests(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join("requests.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["request"].clone())
            .collect()
    }

    fn server(&self, script: Value) -> Server {
        let file = self.dir.path().join("script.json");
        std::fs::write(&file, script.to_string()).unwrap();
        let mut child = Command::new(assert_cmd::cargo::cargo_bin("azazel"))
            .env("AZAZEL_HOME", self.dir.path().join("server/home"))
            .env("AZAZEL_ADMIN_USER", USER)
            .env("AZAZEL_ADMIN_PASSWORD", PASSWORD)
            .env("AZAZEL_MOCK_SCRIPT", file)
            .env("AZAZEL_MOCK_REQUESTS", self.dir.path().join("requests.jsonl"))
            .env_remove("OPENAI_API_KEY")
            .env_remove("ANTHROPIC_API_KEY")
            .arg("--cwd")
            .arg(self.dir.path().join("server/project"))
            .args(["--set", "session.auto_name=false", "--no-memory"])
            .args(["--set", "serve.machine_wait_secs=1"])
            .arg("--set")
            .arg(format!(
                "serve.workspaces={}",
                toml_string(&self.dir.path().join("server/workspaces"))
            ))
            .args(["serve", "--port", "0"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = lines_of(child.stdout.take().unwrap());
        let errors = lines_of(child.stderr.take().unwrap());
        let line = lines.recv_timeout(LIMIT).expect("azazel serve printed nothing");
        let port = line
            .strip_prefix("listening on http://127.0.0.1:")
            .unwrap_or_else(|| panic!("unexpected first line {line:?}"))
            .parse()
            .unwrap();
        std::thread::spawn(move || for _ in lines {});
        std::thread::spawn(move || for _ in errors {});
        let mut server = Server {
            child,
            port,
            token: String::new(),
        };
        let (status, body) = server.send(
            "POST",
            "/api/login",
            json!({ "user": USER, "password": PASSWORD, "bearer": true }),
        );
        assert_eq!(status, 200, "{body}");
        server.token = body["token"].as_str().unwrap().to_string();
        server
    }

    fn connector_with(&self, server: &Server, code: &str, extra: &[&str]) -> Child {
        Command::new(assert_cmd::cargo::cargo_bin("azazel"))
            .env("AZAZEL_HOME", self.dir.path().join("pc/home"))
            .env_remove("AZAZEL_MOCK_SCRIPT")
            .arg("--cwd")
            .arg(self.dir.path().join("pc/cwd"))
            .args([
                "connect",
                &format!("http://127.0.0.1:{}", server.port),
                "--code",
                code,
            ])
            .args(extra)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// Pairs and connects the PC; the machine's id once it is online.
    fn connected(&self, server: &Server) -> (Child, String) {
        self.connected_with(server, &[])
    }

    fn connected_with(&self, server: &Server, extra: &[&str]) -> (Child, String) {
        let (_, code) = server.send("POST", "/api/machines/code", json!({}));
        let child = self.connector_with(server, code["code"].as_str().unwrap(), extra);
        let mut id = String::new();
        eventually("the machine coming online", || {
            let (_, list) = server.send("GET", "/api/machines", json!(null));
            match list["machines"].as_array().and_then(|m| m.first()) {
                Some(m) if m["online"] == true => {
                    id = m["id"].as_str().unwrap().to_string();
                    true
                }
                _ => false,
            }
        });
        (child, id)
    }
}

impl Server {
    fn raw(&self, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> (u16, String) {
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nContent-Length: {}\r\n",
            self.port,
            body.len()
        );
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let status = raw.split_whitespace().nth(1).unwrap().parse().unwrap();
        (
            status,
            raw.split_once("\r\n\r\n")
                .map(|(_, b)| b.to_string())
                .unwrap_or_default(),
        )
    }

    /// A signed-in request (a bearer token once there is one); the status and the JSON body.
    fn send(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let mut headers = vec![
            ("X-Azazel", "1".to_string()),
            ("Origin", format!("http://127.0.0.1:{}", self.port)),
        ];
        if !self.token.is_empty() {
            headers.push(("Authorization", format!("Bearer {}", self.token)));
        }
        let text = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let (status, text) = self.raw(method, path, &headers, &text);
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    fn start_session(&self, machine: &str, cwd: &Path) -> String {
        let (status, body) = self.send(
            "POST",
            "/api/sessions",
            json!({ "cwd": cwd, "machine": machine, "prompt": "go", "mode": "auto", "trust": true }),
        );
        assert_eq!(status, 200, "{body}");
        body["id"].as_str().unwrap().to_string()
    }
}

fn shared_folder(server: &Server) -> PathBuf {
    let (_, list) = server.send("GET", "/api/machines", json!(null));
    PathBuf::from(list["machines"][0]["folders"][0].as_str().unwrap())
}

/// Waits for the scripted provider to have been asked `n` times; a session that failed says why.
fn wait_requests(world: &World, server: &Server, n: usize) {
    let started = Instant::now();
    while world.requests().len() < n {
        assert!(
            started.elapsed() < LIMIT,
            "the provider was asked {} times, not {n}; files: {}; sessions: {}",
            world.requests().len(),
            dump(&world.dir.path().join("server/home")),
            server.send("GET", "/api/sessions", json!(null)).1
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn dump(root: &Path) -> String {
    let mut out = String::new();
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out += &dump(&p);
        } else if p.extension().is_some_and(|x| x == "jsonl" || x == "log")
            && !p.to_string_lossy().contains("requests")
        {
            let t = std::fs::read_to_string(&p).unwrap_or_default();
            out += &format!(
                "
== {}
{}",
                p.display(),
                t.chars().take(2500).collect::<String>()
            );
        }
    }
    out
}

fn script(steps: &[Value]) -> Value {
    json!({ "lead": steps })
}

fn last_request_text(world: &World) -> String {
    world.requests().last().map(Value::to_string).unwrap_or_default()
}

#[test]
fn a_session_on_a_pc_writes_inside_its_folder_and_is_refused_outside_it() {
    let world = World::new("full");
    let fixture = std::fs::read_to_string(crate::common::script_fixture("machine_write_shell.json")).unwrap();
    let server = world.server(serde_json::from_str(&fixture).unwrap());
    let (mut pc, id) = world.connected(&server);
    let shared = shared_folder(&server);
    server.start_session(&id, &shared);
    wait_requests(&world, &server, 5);

    assert_eq!(
        std::fs::read_to_string(shared.join("hello.txt")).unwrap(),
        "from the pc
"
    );
    eventually("the shell command's file", || shared.join("shell.txt").exists());
    assert!(!shared.parent().unwrap().join("outside.txt").exists());
    assert!(!world.dir.path().join("server/workspaces/hello.txt").exists());
    assert!(
        !world
            .dir
            .path()
            .join("server/home/machines")
            .join(&id)
            .join("hello.txt")
            .exists()
    );
    let last = last_request_text(&world);
    assert!(last.contains("outside the folders this PC shares"), "{last}");
    let _ = pc.kill();
    let _ = pc.wait();
}

#[test]
fn a_pc_that_allows_edit_offers_no_shell() {
    let world = World::new("edit");
    let server = world.server(script(&[crate::common::text("done")]));
    let (mut pc, id) = world.connected(&server);
    let shared = shared_folder(&server);
    server.start_session(&id, &shared);
    wait_requests(&world, &server, 1);
    let names = crate::common::tool_names(&world.requests()[0]);
    assert!(names.contains(&"write".to_string()), "{names:?}");
    assert!(!names.contains(&"shell".to_string()), "{names:?}");
    let _ = pc.kill();
    let _ = pc.wait();
}

#[test]
fn a_call_for_a_pc_that_went_away_fails_after_the_wait() {
    let world = World::new("full");
    let server = world.server(script(&[
        crate::common::call("c1", "write", json!({ "path": "late.txt", "content": "x" })),
        crate::common::text("done"),
    ]));
    let (mut pc, id) = world.connected(&server);
    let shared = shared_folder(&server);
    pc.kill().unwrap();
    let _ = pc.wait();
    eventually("the server noticing", || {
        let (_, list) = server.send("GET", "/api/machines", json!(null));
        list["machines"][0]["online"] == false
    });
    server.start_session(&id, &shared);
    wait_requests(&world, &server, 2);
    let last = last_request_text(&world);
    assert!(last.contains("offline"), "{last}");
    assert!(!shared.join("late.txt").exists());
}

#[test]
fn revoking_a_machine_stops_its_connector_and_deletes_its_token() {
    let world = World::new("full");
    let server = world.server(script(&[crate::common::text("done")]));
    let (mut pc, id) = world.connected(&server);
    let token_file = world.dir.path().join("pc/home/connect.json");
    assert!(token_file.exists());
    let (status, _) = server.send("DELETE", &format!("/api/machines/{id}"), json!(null));
    assert_eq!(status, 204);
    eventually("the connector ending", || pc.try_wait().unwrap().is_some());
    assert!(!token_file.exists());
    let (_, list) = server.send("GET", "/api/machines", json!(null));
    assert_eq!(list["machines"].as_array().unwrap().len(), 0);
}

#[test]
fn a_wrong_pair_code_is_refused_and_then_limited() {
    let world = World::new("full");
    let server = world.server(script(&[crate::common::text("done")]));
    let wrong = json!({ "code": "WRONGCODE", "name": "x", "os": "test" }).to_string();
    let headers = [("X-Azazel", "1".to_string())];
    assert_eq!(server.raw("POST", "/api/machines/pair", &headers, &wrong).0, 401);
    let limited = (0..200).any(|_| server.raw("POST", "/api/machines/pair", &headers, &wrong).0 == 429);
    assert!(limited, "guessing was never limited");
    let (_, code) = server.send("POST", "/api/machines/code", json!({}));
    let right = json!({ "code": code["code"], "name": "x", "os": "test" }).to_string();
    assert_eq!(server.raw("POST", "/api/machines/pair", &headers, &right).0, 429);
}

#[test]
fn the_allow_flag_overrides_the_configured_level() {
    let world = World::new("read");
    let server = world.server(script(&[crate::common::text("done")]));
    let (mut pc, id) = world.connected_with(&server, &["--allow", "full"]);
    let shared = shared_folder(&server);
    server.start_session(&id, &shared);
    wait_requests(&world, &server, 1);
    let names = crate::common::tool_names(&world.requests()[0]);
    assert!(names.contains(&"shell".to_string()), "{names:?}");
    let _ = pc.kill();
    let _ = pc.wait();
}

#[test]
fn two_sessions_on_one_pc_may_reuse_a_provider_call_id() {
    let world = World::new("edit");
    let server = world.server(script(&[
        crate::common::call("c1", "write", json!({ "path": "one.txt", "content": "1" })),
        crate::common::call("c1", "write", json!({ "path": "two.txt", "content": "2" })),
        crate::common::text("done"),
        crate::common::text("done"),
    ]));
    let (mut pc, id) = world.connected(&server);
    let shared = shared_folder(&server);
    server.start_session(&id, &shared);
    server.start_session(&id, &shared);
    eventually("both files", || {
        shared.join("one.txt").exists() && shared.join("two.txt").exists()
    });
    let _ = pc.kill();
    let _ = pc.wait();
}

#[test]
fn a_machine_session_has_no_eval_debug_or_run_code_tools() {
    let world = World::new("full");
    let server = world.server(script(&[crate::common::text("done")]));
    let (mut pc, id) = world.connected(&server);
    let shared = shared_folder(&server);
    server.start_session(&id, &shared);
    wait_requests(&world, &server, 1);
    let names = crate::common::tool_names(&world.requests()[0]);
    assert!(names.contains(&"write".to_string()), "{names:?}");
    for gone in ["eval", "run_code"] {
        assert!(!names.contains(&gone.to_string()), "{names:?}");
    }
    assert!(!names.iter().any(|n| n.starts_with("debug")), "{names:?}");
    for gone in [
        "http",
        "browser",
        "generate_image",
        "web_fetch",
        "web_grep",
        "web_search",
    ] {
        assert!(!names.contains(&gone.to_string()), "{names:?}");
    }
    assert!(!names.iter().any(|n| n.starts_with("mcp")), "{names:?}");
    let _ = pc.kill();
    let _ = pc.wait();
}
