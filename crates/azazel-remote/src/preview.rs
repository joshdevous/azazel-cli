//! `/preview/{port}/...`: a server the agent started on this machine's localhost, shown through
//! this one. Plain requests and WebSocket upgrades (hot reload) are passed on.
//!
//! The target host is never read from the request: it is `127.0.0.1`, then `::1`, and only the
//! port comes from the path. The remote server's own port is refused. Only a control device may
//! use it, and only on a server with `remote.full_access` (what a page served from there can reach
//! is what a terminal can reach). The path is passed on whole, `/preview/{port}/...`, so the
//! previewed server must be started with that base path (`vite --base /preview/5173/`).
//!
//! The previewed page is served with `Content-Security-Policy: sandbox ...` without
//! `allow-same-origin`: it runs in an opaque origin and cannot read the remote page's storage or
//! call its API with the sign-in. Because a request of such a page is cross-site, the browser would
//! not send it the `SameSite=Strict` sign-in cookie, so the first navigation also sets a cookie of
//! its own for `/preview/` only (it is accepted only on these routes). Neither cookie, nor an
//! `Authorization` header, nor `X-Azazel` reaches the previewed server, and its `Set-Cookie` is dropped.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{HOST, HeaderName, ORIGIN, SET_COOKIE};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

use crate::http::{Res, error, header, signed_in};
use crate::server::{Place, Shared};

/// The cookie that carries a device's token to the pages it previews.
pub(crate) const COOKIE: &str = "azazel_preview";
/// Connections (requests in flight and open WebSockets) one device may hold to previews.
const PER_DEVICE: usize = 16;
const REQUEST_LIMIT: usize = 10 * 1024 * 1024;
const RESPONSE_LIMIT: usize = 32 * 1024 * 1024;
const CONNECT: Duration = Duration::from_secs(5);
const ANSWER: Duration = Duration::from_secs(30);
const SANDBOX: &str = "sandbox allow-scripts allow-forms allow-popups";
const HOP: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

#[derive(Default)]
pub(crate) struct Previews(Mutex<HashMap<String, usize>>);

struct Slot(Arc<Previews>, String);

impl Previews {
    fn acquire(this: &Arc<Previews>, device: &str) -> Option<Slot> {
        let mut held = this.0.lock().unwrap_or_else(|e| e.into_inner());
        let count = held.entry(device.to_string()).or_insert(0);
        if *count >= PER_DEVICE {
            return None;
        }
        *count += 1;
        Some(Slot(this.clone(), device.to_string()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = held.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.1);
            }
        }
    }
}

fn value(text: &str) -> hyper::header::HeaderValue {
    hyper::header::HeaderValue::from_str(text).unwrap_or_else(|_| hyper::header::HeaderValue::from_static(""))
}

pub(crate) async fn handle(
    shared: &Arc<Shared>,
    place: Arc<Place>,
    secure: bool,
    req: Request<Incoming>,
) -> Res {
    // A page of another site must not be able to use the Strict cookie; "null" is a sandboxed page,
    // which is what a preview itself is.
    if let Some(origin) = header(&req, ORIGIN)
        && origin != "null"
        && !shared.origin_ok(origin)
    {
        return error(403, "that origin is not one of this server's pages");
    }
    let (token, device) = match signed_in(shared, &req, false).await {
        Ok(found) => found,
        Err(res) => return *res,
    };
    if let Err(why) = crate::policy::preview_allowed(device.access, shared.grants) {
        return error(403, &why);
    }
    let path = req.uri().path().to_string();
    let rest = &path["/preview/".len()..];
    let port = rest.split_once('/').map_or(rest, |(port, _)| port);
    let port = match port.parse::<u16>() {
        Ok(port) if port != 0 && port != shared.port => port,
        _ => {
            return error(
                400,
                "a preview port is a number from 1 to 65535 other than this server's own",
            );
        }
    };
    if !rest.contains('/') {
        let mut res = Response::new(Full::default());
        *res.status_mut() = StatusCode::PERMANENT_REDIRECT;
        res.headers_mut()
            .insert("location", value(&format!("/preview/{port}/")));
        return res;
    }
    let Some(slot) = Previews::acquire(&shared.previews, &device.id) else {
        return error(429, "too many preview connections open");
    };
    let mut res = forward(port, place, slot, req).await;
    res.headers_mut()
        .insert("content-security-policy", value(SANDBOX));
    res.headers_mut().insert("x-frame-options", value("DENY"));
    if res.status() != StatusCode::SWITCHING_PROTOCOLS {
        res.headers_mut().append(
            SET_COOKIE,
            value(&format!(
                "{COOKIE}={token}; HttpOnly; Path=/preview/; {}",
                if secure {
                    "SameSite=None; Secure"
                } else {
                    "SameSite=Lax"
                }
            )),
        );
    }
    res
}

async fn connect(port: u16) -> Option<TcpStream> {
    for ip in [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)] {
        if let Ok(Ok(stream)) =
            tokio::time::timeout(CONNECT, TcpStream::connect(SocketAddr::new(ip, port))).await
        {
            return Some(stream);
        }
    }
    None
}

fn bad_gateway(why: &str) -> Res {
    error(502, why)
}

async fn forward(port: u16, place: Arc<Place>, slot: Slot, mut req: Request<Incoming>) -> Res {
    let upgrade = header(&req, "upgrade").is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let own_cookie = |name: &str| name == COOKIE || name.starts_with("azazel_");
    let mut out = Request::builder()
        .method(req.method().clone())
        .uri(req.uri().path_and_query().map_or("/", |p| p.as_str()).to_string());
    for (name, v) in req.headers() {
        let n = name.as_str();
        let dropped = n == "host"
            || n == "authorization"
            || n == "x-azazel"
            || n == "origin"
            || n == "referer"
            || n == "content-length"
            || n == "cookie"
            || (HOP.contains(&n) && !(upgrade && (n == "connection" || n == "upgrade")));
        if !dropped {
            out = out.header(name, v);
        }
    }
    // The other cookies are the previewed site's own.
    let cookies: Vec<&str> = req
        .headers()
        .get_all("cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .map(str::trim)
        .filter(|part| !part.is_empty() && !own_cookie(part.split_once('=').map_or(*part, |(n, _)| n)))
        .collect();
    if !cookies.is_empty() {
        out = out.header("cookie", cookies.join("; "));
    }
    out = out.header(HOST, format!("127.0.0.1:{port}"));
    let client_side = if upgrade && *req.method() == Method::GET {
        Some(hyper::upgrade::on(&mut req))
    } else {
        None
    };
    let body = match Limited::new(req.into_body(), REQUEST_LIMIT).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => return error(413, "the request body is too large for a preview"),
    };
    let Ok(out) = out.body(Full::new(body)) else {
        return error(400, "that request cannot be passed on");
    };
    let Some(stream) = connect(port).await else {
        return bad_gateway("nothing is listening on that port of this machine");
    };
    let Ok((mut sender, conn)) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await else {
        return bad_gateway("the server on that port did not answer as HTTP");
    };
    tokio::spawn(conn.with_upgrades());
    let Ok(Ok(mut answer)) = tokio::time::timeout(ANSWER, sender.send_request(out)).await else {
        return bad_gateway("the server on that port did not answer in time");
    };
    let (status, headers) = (answer.status(), std::mem::take(answer.headers_mut()));
    let mut res = Response::new(Full::default());
    *res.status_mut() = status;
    let own = [
        SET_COOKIE.as_str(),
        "content-security-policy",
        "x-frame-options",
        "content-length",
    ];
    let is_upgrade = status == StatusCode::SWITCHING_PROTOCOLS;
    let names: Vec<HeaderName> = headers.keys().cloned().collect();
    for name in names {
        let n = name.as_str();
        if own.contains(&n) || (HOP.contains(&n) && !(is_upgrade && (n == "connection" || n == "upgrade"))) {
            continue;
        }
        for v in headers.get_all(&name) {
            // A redirect to a path of the server's own root stays under the preview.
            if n == "location"
                && let Ok(text) = v.to_str()
                && text.starts_with('/')
                && !text.starts_with("//")
                && !text.starts_with(&format!("/preview/{port}/"))
            {
                res.headers_mut()
                    .append(&name, value(&format!("/preview/{port}{text}")));
                continue;
            }
            res.headers_mut().append(&name, v.clone());
        }
    }
    if is_upgrade {
        let upstream = hyper::upgrade::on(&mut answer);
        if let Some(client) = client_side {
            tokio::spawn(async move {
                // Keep the connection's places for as long as the socket is open.
                let _keep = (place, slot);
                let (Ok(client), Ok(upstream)) = (client.await, upstream.await) else {
                    return;
                };
                let (mut client, mut upstream) = (TokioIo::new(client), TokioIo::new(upstream));
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
        return res;
    }
    match tokio::time::timeout(ANSWER, Limited::new(answer.into_body(), RESPONSE_LIMIT).collect()).await {
        Ok(Ok(body)) => {
            *res.body_mut() = Full::new(body.to_bytes());
            res
        }
        _ => bad_gateway("the response of that server was too large or did not finish"),
    }
}
