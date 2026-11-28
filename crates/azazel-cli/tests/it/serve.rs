#![cfg(feature = "serve")]

//! `azazel serve` as a program: which binds it accepts, where the first account comes from, and what
//! `azazel serve password` and `azazel serve sessions` do to a server that is running. The server's
//! own rules (limits, origins, proxies) are tested in `azazel-remote`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use crate::common::lines_of;

const LIMIT: Duration = Duration::from_secs(60);
const USER: &str = "owner";
const PASSWORD: &str = "correct horse battery";

/// A home and a folder for workspaces of its own, nothing of the real one.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("project/.azazel")).unwrap();
        std::fs::create_dir_all(dir.path().join("home")).unwrap();
        Sandbox { dir }
    }

    /// `azazel serve …` with no account variables set.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(assert_cmd::cargo::cargo_bin("azazel"));
        command
            .env("AZAZEL_HOME", self.dir.path().join("home"))
            .env_remove("AZAZEL_ADMIN_USER")
            .env_remove("AZAZEL_ADMIN_PASSWORD")
            .env_remove("AZAZEL_ADMIN_PASSWORD_FILE")
            .arg("--cwd")
            .arg(self.dir.path().join("project"))
            .args(["--set", "session.auto_name=false", "--no-memory"])
            .arg("--set")
            .arg(format!(
                "serve.workspaces={}",
                toml_string(&self.dir.path().join("workspaces"))
            ))
            .arg("serve")
            .args(args)
            .stdin(Stdio::null());
        command
    }

    fn server(&self, args: &[&str], user: &str, password: &str) -> Server {
        let mut command = self.command(args);
        command
            .env("AZAZEL_ADMIN_USER", user)
            .env("AZAZEL_ADMIN_PASSWORD", password);
        Server::start(command)
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }
}

fn toml_string(path: &Path) -> String {
    format!("\"{}\"", path.display().to_string().replace('\\', "/"))
}

/// A running `azazel serve --port 0`, stopped when it goes.
struct Server {
    child: Child,
    port: u16,
}

impl Server {
    fn start(mut command: Command) -> Server {
        let mut child = command
            .args(["--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = lines_of(child.stdout.take().unwrap());
        let errors = lines_of(child.stderr.take().unwrap());
        let line = lines.recv_timeout(LIMIT).unwrap_or_else(|_| {
            let _ = child.kill();
            panic!(
                "azazel serve printed nothing: {:?}",
                errors.try_iter().collect::<Vec<_>>()
            )
        });
        let port = line
            .strip_prefix("listening on http://127.0.0.1:")
            .unwrap_or_else(|| panic!("unexpected first line {line:?}"))
            .parse()
            .unwrap();
        std::thread::spawn(move || for _ in lines {});
        std::thread::spawn(move || for _ in errors {});
        Server { child, port }
    }

    /// One request with `Connection: close`; the status and the body.
    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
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
        let body = raw
            .split_once("\r\n\r\n")
            .map(|(_, body)| body)
            .unwrap_or_default();
        (status, body.to_string())
    }

    /// Signs in with a bearer token asked for; the status and the token when it worked.
    fn login(&self, user: &str, password: &str) -> (u16, Option<String>) {
        let origin = format!("http://127.0.0.1:{}", self.port);
        let body = serde_json::json!({ "user": user, "password": password, "bearer": true }).to_string();
        let (status, text) = self.request(
            "POST",
            "/api/login",
            &[("X-Azazel", "1"), ("Origin", &origin)],
            &body,
        );
        let token = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|json| json["token"].as_str().map(str::to_string));
        (status, token)
    }

    fn status_with(&self, token: &str) -> u16 {
        self.request(
            "GET",
            "/api/account",
            &[("Authorization", &format!("Bearer {token}"))],
            "",
        )
        .0
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Waits until `check` holds.
fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < LIMIT, "{what} never happened");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_server_starts_with_the_account_of_the_environment_and_says_where_it_listens() {
    let sandbox = Sandbox::new();
    let server = sandbox.server(&[], USER, PASSWORD);
    let (status, token) = server.login(USER, PASSWORD);
    assert_eq!(status, 200);
    assert_eq!(server.status_with(&token.unwrap()), 200);
    assert_eq!(server.request("GET", "/health", &[], "").0, 200);
}

#[test]
fn a_server_without_an_account_does_not_start() {
    let sandbox = Sandbox::new();
    let output = sandbox.command(&["--port", "0"]).output().unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("AZAZEL_ADMIN_USER"), "{text}");
}

#[test]
fn a_public_address_over_plain_http_is_refused_unless_asked_for() {
    let sandbox = Sandbox::new();
    let mut command = sandbox.command(&["--bind", "0.0.0.0", "--port", "0"]);
    command
        .env("AZAZEL_ADMIN_USER", USER)
        .env("AZAZEL_ADMIN_PASSWORD", PASSWORD);
    let refused = command.output().unwrap();
    assert!(!refused.status.success());
    let text = String::from_utf8_lossy(&refused.stderr);
    assert!(text.contains("--insecure-http"), "{text}");

    // Behind a proxy that speaks https, or with the flag, it starts.
    let mut allowed = sandbox.command(&["--bind", "0.0.0.0", "--insecure-http"]);
    allowed
        .env("AZAZEL_ADMIN_USER", USER)
        .env("AZAZEL_ADMIN_PASSWORD", PASSWORD);
    let mut child = allowed
        .args(["--port", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let lines = lines_of(child.stdout.take().unwrap());
    let line = lines.recv_timeout(LIMIT);
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        line.is_ok_and(|line| line.starts_with("listening on http://0.0.0.0:")),
        "--insecure-http did not start the server"
    );
}

#[test]
fn the_environment_makes_the_account_only_once() {
    let sandbox = Sandbox::new();
    sandbox.server(&[], USER, PASSWORD).stop();
    // The variables now name somebody else: the account that exists is not touched.
    let server = sandbox.server(&[], "intruder", "another long password");
    assert_eq!(server.login("intruder", "another long password").0, 401);
    assert_eq!(server.login(USER, PASSWORD).0, 200);
}

#[test]
fn password_resets_it_and_signs_every_session_out() {
    let sandbox = Sandbox::new();
    let server = sandbox.server(&[], USER, PASSWORD);
    let token = server.login(USER, PASSWORD).1.unwrap();
    assert_eq!(server.status_with(&token), 200);

    let short = sandbox.run(&["password"], "short\n");
    assert!(!short.status.success());
    assert_eq!(
        server.status_with(&token),
        200,
        "a refused password must not sign anybody out"
    );

    let reset = sandbox.run(&["password"], "a brand new password\n");
    assert!(
        reset.status.success(),
        "{}",
        String::from_utf8_lossy(&reset.stderr)
    );
    // The running server notices within a few seconds.
    eventually("the old session being signed out", || {
        server.status_with(&token) == 401
    });
    assert_eq!(server.login(USER, PASSWORD).0, 401);
    assert_eq!(server.login(USER, "a brand new password").0, 200);
}

#[test]
fn sessions_lists_and_revokes_them_from_outside() {
    let sandbox = Sandbox::new();
    let server = sandbox.server(&[], USER, PASSWORD);
    let token = server.login(USER, PASSWORD).1.unwrap();

    let listed = sandbox.run(&["sessions"], "");
    assert!(listed.status.success());
    let text = String::from_utf8_lossy(&listed.stdout);
    assert!(text.contains("127.0.0.1"), "{text}");

    let revoked = sandbox.run(&["sessions", "--revoke-all"], "");
    assert!(revoked.status.success());
    eventually("the session being signed out", || {
        server.status_with(&token) == 401
    });
    let after = sandbox.run(&["sessions"], "");
    assert!(String::from_utf8_lossy(&after.stdout).contains("nobody is signed in"));
}
