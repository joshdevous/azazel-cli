//! The projects, git and GitHub routes: who may call them, and that nothing reaches the stub when refused.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use azazel_remote::{Access, Conn, Options, Server, SessionInfo, Sessions, StartError};
use serde_json::{Value, json};

use crate::common::*;

#[derive(Default)]
struct Stub {
    calls: AtomicUsize,
}

impl Stub {
    fn hit(&self) -> Result<Value, StartError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(json!({}))
    }
}

#[async_trait]
impl Sessions for Stub {
    async fn list(&self) -> Vec<SessionInfo> {
        Vec::new()
    }
    async fn open(&self, _id: &str) -> Result<Conn, String> {
        Err("none".into())
    }
    async fn projects(&self) -> Result<Value, StartError> {
        self.hit()
    }
    async fn project_clone(&self, _r: &str) -> Result<Value, StartError> {
        self.hit()
    }
    async fn project_mkdir(&self, _n: &str) -> Result<Value, StartError> {
        self.hit()
    }
    async fn project_files(&self, _p: &str, _path: &str) -> Result<Value, StartError> {
        self.hit()
    }
    async fn project_file(&self, _p: &str, _path: &str) -> Result<Value, StartError> {
        self.hit()
    }
    fn can_terminal(&self) -> bool {
        true
    }
    async fn project_terminal(
        &self,
        _p: &str,
        _size: (u16, u16),
        _who: &str,
    ) -> Result<Arc<dyn azazel_remote::TermHandle>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err("no shell in this test".into())
    }
    async fn project_git(&self, _p: &str, _o: &str, _a: Value) -> Result<Value, StartError> {
        self.hit()
    }
    async fn github(&self) -> Result<Value, StartError> {
        self.hit()
    }
    async fn github_sign_in(&self, _t: &str) -> Result<Value, StartError> {
        self.hit()
    }
    async fn github_sign_out(&self) -> Result<(), StartError> {
        self.hit().map(|_| ())
    }
    async fn github_repos(&self, _q: Option<&str>) -> Result<Value, StartError> {
        self.hit()
    }
}

async fn start(full_access: bool) -> (Server, Arc<Stub>) {
    let stub = Arc::new(Stub::default());
    let options = Options {
        full_access,
        ..options()
    };
    (Server::start(options, stub.clone()).await.unwrap(), stub)
}

const ROUTES: [(&str, &str, &str); 11] = [
    ("GET", "/api/projects/abc123/files?path=", ""),
    ("GET", "/api/projects/abc123/file?path=a.txt", ""),
    ("GET", "/api/projects", ""),
    ("POST", "/api/projects/clone", r#"{"repo":"a/b"}"#),
    ("POST", "/api/projects/mkdir", r#"{"name":"x"}"#),
    ("GET", "/api/projects/abc123/git/status", ""),
    ("POST", "/api/projects/abc123/git/push", "{}"),
    ("GET", "/api/github", ""),
    ("PUT", "/api/github/token", r#"{"token":"ghp_abcdefgh"}"#),
    ("DELETE", "/api/github", ""),
    ("GET", "/api/github/repos", ""),
];

#[tokio::test]
async fn without_full_access_or_with_a_view_link_every_route_is_refused() {
    let (plain, stub) = start(false).await;
    let bearer = format!("Bearer {}", pair(&plain, Access::Control).await);
    for (method, path, body) in ROUTES {
        let headers = [("Authorization", bearer.as_str()), ("X-Azazel", "1")];
        assert_eq!(
            request(plain.port(), method, path, &headers, body).await.status,
            403,
            "{method} {path}"
        );
    }
    let (full, full_stub) = start(true).await;
    let view = format!("Bearer {}", pair(&full, Access::View).await);
    for (method, path, body) in ROUTES {
        let headers = [("Authorization", view.as_str()), ("X-Azazel", "1")];
        assert_eq!(
            request(full.port(), method, path, &headers, body).await.status,
            403,
            "{method} {path}"
        );
    }
    assert_eq!(
        stub.calls.load(Ordering::SeqCst) + full_stub.calls.load(Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn a_change_needs_the_header_and_a_cookie_one_needs_the_servers_origin() {
    let (server, stub) = start(true).await;
    let link = server.link(Access::Control);
    let body = json!({ "secret": secret(&link.url) }).to_string();
    let paired = request(server.port(), "POST", "/api/pair", &[("X-Azazel", "1")], &body).await;
    let cookie = paired.headers["set-cookie"]
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let own = format!("http://127.0.0.1:{}", server.port());
    for (method, path, body) in ROUTES.into_iter().filter(|r| r.0 != "GET") {
        for headers in [
            vec![("Cookie", cookie.as_str()), ("Origin", own.as_str())],
            vec![("Cookie", cookie.as_str()), ("X-Azazel", "1")],
            vec![
                ("Cookie", cookie.as_str()),
                ("X-Azazel", "1"),
                ("Origin", "https://evil.example"),
            ],
        ] {
            assert_eq!(
                request(server.port(), method, path, &headers, body).await.status,
                403,
                "{method} {path}"
            );
        }
    }
    assert_eq!(stub.calls.load(Ordering::SeqCst), 0);
    let good = [
        ("Cookie", cookie.as_str()),
        ("X-Azazel", "1"),
        ("Origin", own.as_str()),
    ];
    assert_eq!(
        request(
            server.port(),
            "POST",
            "/api/projects/abc123/git/push",
            &good,
            "{}"
        )
        .await
        .status,
        200
    );
    assert_eq!(
        request(server.port(), "POST", "/api/projects/abc123/git/rm", &good, "{}")
            .await
            .status,
        404
    );
}

async fn project_socket(port: u16, token: &str, origin: &str) -> Result<crate::common::Socket, u16> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://127.0.0.1:{port}/api/projects/abc123/terminal")
        .into_client_request()
        .unwrap();
    request.headers_mut().insert("origin", origin.parse().unwrap());
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    match tokio_tungstenite::connect_async(request).await {
        Ok((socket, _)) => Ok(socket),
        Err(tokio_tungstenite::tungstenite::Error::Http(res)) => Err(res.status().as_u16()),
        Err(e) => panic!("{e}"),
    }
}

#[tokio::test]
async fn a_projects_terminal_is_refused_to_view_devices_and_servers_without_full_access() {
    let (plain, stub) = start(false).await;
    let token = pair(&plain, Access::Control).await;
    let own = format!("http://127.0.0.1:{}", plain.port());
    assert_eq!(project_socket(plain.port(), &token, &own).await.err(), Some(403));
    let (full, full_stub) = start(true).await;
    let view = pair(&full, Access::View).await;
    let own = format!("http://127.0.0.1:{}", full.port());
    assert_eq!(project_socket(full.port(), &view, &own).await.err(), Some(403));
    assert_eq!(
        stub.calls.load(Ordering::SeqCst) + full_stub.calls.load(Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn a_projects_terminal_needs_a_token_and_the_servers_own_origin() {
    let (full, stub) = start(true).await;
    let token = pair(&full, Access::Control).await;
    // A foreign origin never reaches the shell: refused at the upgrade or closed at once.
    if let Ok(mut socket) = project_socket(full.port(), &token, "http://evil.example").await {
        use futures::StreamExt;
        let first = tokio::time::timeout(WAIT, socket.next()).await.expect("a close");
        assert!(matches!(
            first,
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_))) | None | Some(Err(_))
        ));
    }
    assert_eq!(stub.calls.load(Ordering::SeqCst), 0);
    let own = format!("http://127.0.0.1:{}", full.port());
    let mut anonymous = project_socket(full.port(), "", &own).await;
    if let Ok(socket) = anonymous.as_mut() {
        use futures::StreamExt;
        let first = tokio::time::timeout(WAIT, socket.next()).await.expect("a close");
        assert!(matches!(
            first,
            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_))) | None | Some(Err(_))
        ));
    }
    assert_eq!(stub.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_path_that_only_ends_like_the_terminal_route_is_not_found() {
    let (full, stub) = start(true).await;
    let bearer = format!("Bearer {}", pair(&full, Access::Control).await);
    let headers = [("Authorization", bearer.as_str()), ("X-Azazel", "1")];
    for path in [
        "/api/projects/terminal",
        "/api/projects//terminal",
        "/api/projects/a/b/terminal",
    ] {
        assert_eq!(
            request(full.port(), "GET", path, &headers, "").await.status,
            404,
            "{path}"
        );
    }
    // Without a sign-in the same path is refused, not a crash.
    assert_eq!(
        request(full.port(), "GET", "/api/projects/terminal", &[], "")
            .await
            .status,
        401
    );
    assert_eq!(stub.calls.load(Ordering::SeqCst), 0);
}
