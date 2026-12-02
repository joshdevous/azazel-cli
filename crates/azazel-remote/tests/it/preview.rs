use azazel_remote::{Access, Options, Server};
use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::Message;

use crate::common::*;

/// A previewed server: answers a plain request with the request it got as the body, with a cookie
/// of its own, and echoes WebSocket messages.
async fn upstream() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut peek = [0u8; 2048];
                let n = stream.peek(&mut peek).await.unwrap();
                if String::from_utf8_lossy(&peek[..n]).to_ascii_lowercase().contains("upgrade: websocket") {
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    while let Some(Ok(message)) = socket.next().await {
                        if message.is_text() && socket.send(message).await.is_err() {
                            break;
                        }
                    }
                    return;
                }
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: theirs=1; Path=/\r\nConnection: close\r\n\r\n",
                    raw.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&raw).await;
            });
        }
    });
    port
}

async fn full() -> Server {
    let (fake, _r) = Fake::new();
    let options = Options {
        full_access: true,
        ..options()
    };
    Server::start(options, fake).await.unwrap()
}

fn auth(token: &str) -> String {
    format!("Bearer {token}")
}

#[tokio::test]
async fn a_control_device_gets_the_previewed_page_without_its_credentials() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let bearer = auth(&token);
    let cookie = format!("azazel_device={token}; azazel_preview={token}; mine=2");
    let path = format!("/preview/{up}/app?x=1");
    let headers = [("Authorization", bearer.as_str()), ("Cookie", cookie.as_str()), ("X-Azazel", "1")];
    let answer = request(server.port(), "GET", &path, &headers, "").await;
    assert_eq!(answer.status, 200);
    let seen = answer.text().to_ascii_lowercase();
    assert!(seen.starts_with("get /preview/"), "{seen}");
    assert!(seen.contains("mine=2"), "{seen}");
    assert!(!seen.contains(&token.to_ascii_lowercase()), "{seen}");
    assert!(!seen.contains("authorization") && !seen.contains("x-azazel"), "{seen}");
    assert!(seen.contains(&format!("host: 127.0.0.1:{up}")), "{seen}");
    assert!(answer.headers["content-security-policy"].starts_with("sandbox "));
    let set = &answer.headers["set-cookie"];
    assert!(set.starts_with("azazel_preview=") && set.contains("Path=/preview/"), "{set}");
    assert!(!answer.headers.values().any(|v| v.contains("theirs=1")));
}

#[tokio::test]
async fn the_preview_cookie_signs_in_only_under_preview() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let cookie = format!("azazel_preview={token}");
    let ok = request(server.port(), "GET", &format!("/preview/{up}/"), &[("Cookie", &cookie)], "").await;
    assert_eq!(ok.status, 200);
    let api = request(server.port(), "GET", "/api/me", &[("Cookie", &cookie)], "").await;
    assert_eq!(api.status, 401);
}

#[tokio::test]
async fn previews_refuse_view_links_anonymous_callers_and_servers_without_full_access() {
    let (server, up) = (full().await, upstream().await);
    let path = format!("/preview/{up}/");
    let view = pair(&server, Access::View).await;
    let v = auth(&view);
    assert_eq!(request(server.port(), "GET", &path, &[("Authorization", &v)], "").await.status, 403);
    assert_eq!(request(server.port(), "GET", &path, &[], "").await.status, 401);
    let (plain, _) = {
        let (fake, _r) = Fake::new();
        (Server::start(options(), fake.clone()).await.unwrap(), fake)
    };
    let token = pair(&plain, Access::Control).await;
    let t = auth(&token);
    assert_eq!(request(plain.port(), "GET", &path, &[("Authorization", &t)], "").await.status, 403);
}

#[tokio::test]
async fn a_request_cannot_choose_the_host_or_the_servers_own_port() {
    let (server, _up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let t = auth(&token);
    let h = [("Authorization", t.as_str())];
    for path in ["/preview/example.com/", "/preview/10.0.0.1:80/", "/preview/0/", "/preview/65536/", "/preview/@evil.com/"] {
        assert_eq!(request(server.port(), "GET", path, &h, "").await.status, 400, "{path}");
    }
    let own = format!("/preview/{}/", server.port());
    assert_eq!(request(server.port(), "GET", &own, &h, "").await.status, 400);
}

#[tokio::test]
async fn a_websocket_is_passed_through() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let mut req = format!("ws://127.0.0.1:{}/preview/{up}/hmr", server.port())
        .into_client_request()
        .unwrap();
    req.headers_mut().insert("authorization", auth(&token).parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    socket.send(Message::text("hello")).await.unwrap();
    let echo = tokio::time::timeout(WAIT, socket.next()).await.unwrap().unwrap().unwrap();
    assert_eq!(echo, Message::text("hello"));
}
