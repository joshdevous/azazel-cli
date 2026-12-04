//! The machine routes: who may call them, and that nothing reaches the sessions when refused.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use azazel_remote::{
    Access, Conn, MachineCode, MachineInfo, MachinePaired, Options, Server, SessionInfo, Sessions, StartError,
};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::common::*;

#[derive(Default)]
struct Stub {
    calls: AtomicUsize,
}

#[async_trait]
impl Sessions for Stub {
    async fn list(&self) -> Vec<SessionInfo> {
        Vec::new()
    }
    async fn open(&self, _id: &str) -> Result<Conn, String> {
        Err("none".into())
    }
    async fn machines(&self) -> Result<Vec<MachineInfo>, StartError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
    async fn machine_code(&self) -> Result<MachineCode, StartError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(MachineCode {
            code: "ABCD2345".into(),
            expires: "2030-01-01T00:00:00Z".into(),
        })
    }
    async fn machine_pair(&self, _c: &str, _n: &str, _o: &str) -> Result<MachinePaired, StartError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(StartError::Invalid("no".into()))
    }
    async fn machine_revoke(&self, _id: &str) -> Result<(), StartError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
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

const ROUTES: [(&str, &str, &str); 3] = [
    ("GET", "/api/machines", ""),
    ("POST", "/api/machines/code", "{}"),
    ("DELETE", "/api/machines/abc123", ""),
];

#[tokio::test]
async fn machine_routes_need_a_sign_in_a_control_link_and_full_access() {
    let (plain, stub) = start(false).await;
    let bearer = format!("Bearer {}", pair(&plain, Access::Control).await);
    for (method, path, body) in ROUTES {
        let anon = request(plain.port(), method, path, &[("X-Azazel", "1")], body).await;
        assert_eq!(anon.status, 401, "{method} {path} without a session");
        let headers = [("Authorization", bearer.as_str()), ("X-Azazel", "1")];
        assert_eq!(
            request(plain.port(), method, path, &headers, body).await.status,
            403,
            "{method} {path} without full_access"
        );
    }
    let (full, full_stub) = start(true).await;
    let view = format!("Bearer {}", pair(&full, Access::View).await);
    for (method, path, body) in ROUTES {
        let headers = [("Authorization", view.as_str()), ("X-Azazel", "1")];
        assert_eq!(
            request(full.port(), method, path, &headers, body).await.status,
            403,
            "{method} {path} for a view link"
        );
    }
    assert_eq!(
        stub.calls.load(Ordering::SeqCst) + full_stub.calls.load(Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn a_machine_change_needs_the_header_and_a_cookie_one_the_servers_origin() {
    let (server, stub) = start(true).await;
    let link = server.link(Access::Control);
    let body = serde_json::json!({ "secret": secret(&link.url) }).to_string();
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
        request(server.port(), "POST", "/api/machines/code", &good, "{}")
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn the_machine_socket_needs_a_machine_token() {
    let (server, _stub) = start(true).await;
    let url = format!("ws://127.0.0.1:{}/api/machines/ws", server.port());
    let refused = |request: tokio_tungstenite::tungstenite::handshake::client::Request| async move {
        match tokio_tungstenite::connect_async(request).await {
            Err(tokio_tungstenite::tungstenite::Error::Http(res)) => res.status().as_u16(),
            other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
        }
    };
    assert_eq!(refused(url.as_str().into_client_request().unwrap()).await, 401);
    // A signed-in browser's bearer is not a machine token: the stub knows no machine.
    let device = pair(&server, Access::Control).await;
    let mut request = url.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {device}").parse().unwrap());
    assert_ne!(refused(request).await, 101);
}
