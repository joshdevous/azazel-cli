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
                if String::from_utf8_lossy(&peek[..n])
                    .to_ascii_lowercase()
                    .contains("upgrade: websocket")
                {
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
                if raw.starts_with(b"GET /slow") {
                    let _ = stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc")
                        .await;
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    return;
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: theirs=1; Path=/\r\nClear-Site-Data: \"cookies\"\r\nStrict-Transport-Security: max-age=1\r\nService-Worker-Allowed: /\r\nX-Secret: s\r\nLocation: /root\r\nConnection: close\r\n\r\n",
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

/// Mints a preview path for `port` as the device of `token`.
async fn mint(server: &Server, token: &str, port: u16) -> Answer {
    let bearer = auth(token);
    request(
        server.port(),
        "POST",
        "/api/preview",
        &[("Authorization", &bearer), ("X-Azazel", "1")],
        &format!("{{\"port\":{port}}}"),
    )
    .await
}

async fn cap_path(server: &Server, token: &str, port: u16) -> String {
    let answer = mint(server, token, port).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    answer.json()["url"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_cap_shows_the_page_with_only_allowed_headers_and_no_cookie() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let path = format!("{}app?x=1", cap_path(&server, &token, up).await);
    let cookie = format!("azazel_device={token}; mine=2");
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Forwarded-For", "9.9.9.9"),
        ("Cf-Connecting-Ip", "9.9.9.9"),
        ("Accept", "text/html"),
    ];
    let answer = request(server.port(), "GET", &path, &headers, "").await;
    assert_eq!(answer.status, 200);
    let seen = answer.text().to_ascii_lowercase();
    assert!(seen.contains("accept: text/html"), "{seen}");
    for hidden in [
        "cookie",
        "authorization",
        "x-azazel",
        "x-forwarded",
        "cf-",
        "origin",
    ] {
        assert!(!seen.contains(hidden), "{hidden} reached the upstream: {seen}");
    }
    assert!(seen.contains(&format!("host: 127.0.0.1:{up}")), "{seen}");
    let h = &answer.headers;
    assert!(h["content-security-policy"].starts_with("sandbox "));
    assert_eq!(h["x-frame-options"], "DENY");
    assert_eq!(h["cache-control"], "private, no-store");
    assert!(
        h["location"].starts_with("/preview/") && h["location"].ends_with("/root"),
        "{}",
        h["location"]
    );
    // The previewed server never sees the cap or the prefix.
    assert!(seen.starts_with("get /app?x=1 "), "{seen}");
    assert!(!seen.contains("/preview/"), "{seen}");
    assert_eq!(h["access-control-allow-origin"], "*");
    for dropped in [
        "set-cookie",
        "clear-site-data",
        "x-secret",
        "strict-transport-security",
        "service-worker-allowed",
    ] {
        assert!(!h.contains_key(dropped), "{dropped} came back");
    }
}

#[tokio::test]
async fn a_preview_is_never_signed_in_by_the_cookie_or_a_bearer_token() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let bearer = auth(&token);
    let cookie = format!("azazel_device={token}");
    let path = format!("/preview/{up}/");
    let h = [("Authorization", bearer.as_str()), ("Cookie", cookie.as_str())];
    assert_eq!(request(server.port(), "GET", &path, &h, "").await.status, 401);
    let wrong = format!("/preview/{up}/not-a-cap/");
    let answer = request(server.port(), "GET", &wrong, &h, "").await;
    assert_eq!(answer.status, 401);
    assert!(answer.headers["content-security-policy"].starts_with("sandbox "));
}

#[tokio::test]
async fn a_cap_is_for_its_port_and_dies_with_its_device() {
    let (server, up) = (full().await, upstream().await);
    let other = upstream().await;
    let token = pair(&server, Access::Control).await;
    let path = cap_path(&server, &token, up).await;
    let swapped = path.replace(&format!("/{up}/"), &format!("/{other}/"));
    assert_eq!(request(server.port(), "GET", &swapped, &[], "").await.status, 403);
    assert_eq!(request(server.port(), "GET", &path, &[], "").await.status, 200);
    let bearer = auth(&token);
    let out = request(
        server.port(),
        "DELETE",
        "/api/devices",
        &[("Authorization", &bearer), ("X-Azazel", "1")],
        "",
    )
    .await;
    assert_eq!(out.status, 204);
    assert_eq!(request(server.port(), "GET", &path, &[], "").await.status, 401);
}

#[tokio::test]
async fn a_page_of_this_server_cannot_load_a_preview_as_a_script() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let path = cap_path(&server, &token, up).await;
    let bad = [("Sec-Fetch-Site", "same-origin"), ("Sec-Fetch-Dest", "script")];
    assert_eq!(request(server.port(), "GET", &path, &bad, "").await.status, 403);
    let framed = [("Sec-Fetch-Site", "same-origin"), ("Sec-Fetch-Dest", "document")];
    assert_eq!(
        request(server.port(), "GET", &path, &framed, "").await.status,
        200
    );
}

#[tokio::test]
async fn minting_refuses_view_links_anonymous_callers_servers_without_full_access_and_bad_ports() {
    let (server, up) = (full().await, upstream().await);
    let view = pair(&server, Access::View).await;
    assert_eq!(mint(&server, &view, up).await.status, 403);
    let anonymous = request(
        server.port(),
        "POST",
        "/api/preview",
        &[("X-Azazel", "1")],
        "{\"port\":80}",
    )
    .await;
    assert_eq!(anonymous.status, 401);
    let (fake, _r) = Fake::new();
    let plain = Server::start(options(), fake).await.unwrap();
    let control = pair(&plain, Access::Control).await;
    assert_eq!(mint(&plain, &control, up).await.status, 403);
    let token = pair(&server, Access::Control).await;
    for port in [0, server.port()] {
        assert_eq!(mint(&server, &token, port).await.status, 400, "{port}");
    }
    let bearer = auth(&token);
    let text = request(
        server.port(),
        "POST",
        "/api/preview",
        &[("Authorization", &bearer), ("X-Azazel", "1")],
        "{\"port\":\"+80\"}",
    )
    .await;
    assert_eq!(text.status, 400);
    assert_eq!(
        request(server.port(), "GET", "/preview/+80/x/", &[], "")
            .await
            .status,
        400
    );
    assert_eq!(
        request(server.port(), "GET", "/preview/example.com/x/", &[], "")
            .await
            .status,
        400
    );
}

async fn socket_for(server: &Server, path: &str) -> Socket {
    let req = format!("ws://127.0.0.1:{}{path}hmr", server.port())
        .into_client_request()
        .unwrap();
    tokio_tungstenite::connect_async(req).await.unwrap().0
}

#[tokio::test]
async fn a_websocket_is_passed_through_and_closed_when_the_device_is_signed_out() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let path = cap_path(&server, &token, up).await;
    let mut socket = socket_for(&server, &path).await;
    socket.send(Message::text("hello")).await.unwrap();
    let echo = tokio::time::timeout(WAIT, socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(echo, Message::text("hello"));
    let bearer = auth(&token);
    request(
        server.port(),
        "DELETE",
        "/api/devices",
        &[("Authorization", &bearer), ("X-Azazel", "1")],
        "",
    )
    .await;
    loop {
        match tokio::time::timeout(WAIT, socket.next()).await.expect("closed") {
            None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
            Some(Ok(_)) => {}
        }
    }
}

#[tokio::test]
async fn upgrade_on_a_post_is_not_passed_on() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let path = cap_path(&server, &token, up).await;
    let h = [("Upgrade", "websocket"), ("Connection", "Upgrade")];
    let answer = request(server.port(), "POST", &path, &h, "x").await;
    assert_eq!(answer.status, 200);
    assert!(!answer.text().to_ascii_lowercase().contains("upgrade"));
}

#[tokio::test]
async fn a_stream_is_cut_when_the_device_is_signed_out() {
    let (server, up) = (full().await, upstream().await);
    let token = pair(&server, Access::Control).await;
    let path = cap_path(&server, &token, up).await;
    let url = format!("{path}slow");
    let port = server.port();
    let reading = tokio::spawn(async move { request(port, "GET", &url, &[], "").await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let bearer = auth(&token);
    request(
        port,
        "DELETE",
        "/api/devices",
        &[("Authorization", &bearer), ("X-Azazel", "1")],
        "",
    )
    .await;
    tokio::time::timeout(WAIT, reading)
        .await
        .expect("cut off")
        .unwrap();
}
