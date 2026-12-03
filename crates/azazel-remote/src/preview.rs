//! `/preview/{port}/{cap}/...`: a server the agent started on this machine's localhost, shown
//! through this one. Plain requests (streamed both ways) and WebSocket upgrades (hot reload).
//!
//! Access is a capability in the path and nothing else: `POST /api/preview {port}` (a control
//! device, `remote.full_access`) mints an unguessable `cap` bound to that device and port, valid for
//! an hour and dead once the device signs out, is revoked or expires. A request under `/preview/`
//! is never authenticated by the sign-in cookie or a bearer token, and no cookie is ever set, so
//! another site cannot ride on the device's credentials; it would need the cap.
//!
//! The target host is fixed (`127.0.0.1`, then `::1`); only the port comes from the path. Request
//! and response headers pass through allowlists. Every answer carries
//! `Content-Security-Policy: sandbox ...` without `allow-same-origin`, so the page runs in an
//! opaque origin and cannot script this one, and `Access-Control-Allow-Origin: *` (without
//! credentials) so that module scripts and `fetch` from that opaque origin work.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Limited};
use hyper::body::{Frame, Incoming};
use hyper::header::HeaderValue;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

use crate::auth::Device;
use crate::http::{Res, body, controller, error, header, json_reply};
use crate::server::{Place, Shared};

type BoxError = Box<dyn std::error::Error + Send + Sync>;
pub(crate) type Body = BoxBody<Bytes, BoxError>;

const CAP_TTL: Duration = Duration::from_secs(3600);
const CAPS_PER_DEVICE: usize = 32;
/// Connections (requests in flight and open WebSockets) one device may hold to previews, and all together.
const PER_DEVICE: usize = 16;
const IN_ALL: usize = 64;
const REQUEST_LIMIT: usize = 64 * 1024 * 1024;
const RESPONSE_LIMIT: usize = 256 * 1024 * 1024;
const CONNECT: Duration = Duration::from_secs(5);
/// How long the previewed server may take to answer with headers; a request with a body may still
/// be sending it, which counts too. The body that follows is not timed (event streams).
const HEADERS: Duration = Duration::from_secs(30);
const HEADERS_WITH_BODY: Duration = Duration::from_secs(300);
/// How often a long answer or a socket asks whether its sign-in still stands.
const RECHECK: Duration = Duration::from_secs(15);
const SOCKET_IDLE: Duration = Duration::from_secs(600);
const SOCKET_WRITE: Duration = Duration::from_secs(30);
const SANDBOX: &str = "sandbox allow-scripts allow-forms allow-popups";

struct Cap {
    device: Device,
    port: u16,
    expires: SystemTime,
    cancel: CancellationToken,
}

#[derive(Default)]
pub(crate) struct Previews {
    caps: Mutex<HashMap<String, Cap>>,
    /// Open connections: per device, and in all.
    held: Mutex<(HashMap<String, usize>, usize)>,
}

struct Slot(Arc<Previews>, String);

type Found = (Device, SystemTime, CancellationToken);

impl Previews {
    fn mint(
        &self,
        device: &Device,
        port: u16,
        expires: SystemTime,
        cancel: CancellationToken,
        now: SystemTime,
    ) -> Option<String> {
        let mut caps = self.caps.lock().unwrap_or_else(|e| e.into_inner());
        caps.retain(|_, cap| cap.expires > now && !cap.cancel.is_cancelled());
        if caps.values().filter(|cap| cap.device.id == device.id).count() >= CAPS_PER_DEVICE {
            return None;
        }
        let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        // Kept as a digest, as the sign-ins are: the table holds nothing that opens a preview.
        caps.insert(
            hash(&token),
            Cap {
                device: device.clone(),
                port,
                expires,
                cancel,
            },
        );
        Some(token)
    }

    /// The cap if it is known, unexpired, its device still signed in, and for `port`.
    fn lookup(&self, token: &str, port: u16, now: SystemTime) -> Result<Found, u16> {
        let caps = self.caps.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cap) = caps.get(&hash(token)) else {
            return Err(401);
        };
        if cap.expires <= now || cap.cancel.is_cancelled() {
            return Err(401);
        }
        if cap.port != port {
            return Err(403);
        }
        Ok((cap.device.clone(), cap.expires, cap.cancel.clone()))
    }

    fn acquire(this: &Arc<Previews>, device: &str) -> Option<Slot> {
        let mut held = this.held.lock().unwrap_or_else(|e| e.into_inner());
        let mine = held.0.get(device).copied().unwrap_or(0);
        if mine >= PER_DEVICE || held.1 >= IN_ALL {
            return None;
        }
        held.0.insert(device.to_string(), mine + 1);
        held.1 += 1;
        Some(Slot(this.clone(), device.to_string()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = self.0.held.lock().unwrap_or_else(|e| e.into_inner());
        held.1 = held.1.saturating_sub(1);
        if let Some(count) = held.0.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                held.0.remove(&self.1);
            }
        }
    }
}

/// A body that keeps the connection's places until it ends, or until `stop` is cancelled (the
/// device signed out, the cap expired, the server stopped), which cuts a stream off.
struct Held {
    inner: Body,
    stop: Pin<Box<tokio_util::sync::WaitForCancellationFutureOwned>>,
    _keep: (Arc<Place>, Slot, tokio_util::sync::DropGuard),
}

impl hyper::body::Body for Held {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        if self.stop.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Some(Err("the preview ended".into())));
        }
        Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        hyper::body::Body::is_end_stream(&self.inner)
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        hyper::body::Body::size_hint(&self.inner)
    }
}

/// Cancels the returned token when the device's cap or sign-in ends, the server stops, or the
/// token's last guard is dropped. The sign-in is asked again every [`RECHECK`], as another process
/// may revoke it.
fn watch(
    shared: &Arc<Shared>,
    device: Device,
    cancel: CancellationToken,
    left: Duration,
) -> CancellationToken {
    let stop = CancellationToken::new();
    let (task, shared) = (stop.clone(), shared.clone());
    tokio::spawn(async move {
        let end = tokio::time::sleep(left);
        tokio::pin!(end);
        loop {
            tokio::select! {
                _ = task.cancelled() => return,
                _ = cancel.cancelled() => break,
                _ = shared.cancel.cancelled() => break,
                _ = &mut end => break,
                _ = tokio::time::sleep(RECHECK) => {
                    let now = shared.auth.now();
                    if shared.expiry_of(&device).await.is_none_or(|ends| ends <= now) {
                        break;
                    }
                }
            }
        }
        task.cancel();
    });
    stop
}

fn hash(secret: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(secret.as_bytes()))
}

fn empty() -> Body {
    Empty::new()
        .map_err(|never| -> BoxError { match never {} })
        .boxed()
}

/// An answer of the rest of the server, as a body of this module's kind.
pub(crate) fn lift(res: Res) -> Response<Body> {
    res.map(|body| body.map_err(|never| -> BoxError { match never {} }).boxed())
}

fn value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// A port as the path writes it: digits only, 1 to 65535, not this server's own.
fn port_of(text: &str, own: u16) -> Option<u16> {
    if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|port| *port != 0 && *port != own)
}

#[derive(Deserialize)]
struct MintBody {
    port: u16,
}

/// `POST /api/preview {"port": 5173}`: the path the page opens.
pub(crate) async fn mint(shared: &Arc<Shared>, req: Request<Incoming>) -> Res {
    let device = match controller(shared, &req).await {
        Ok(device) => device,
        Err(res) => return *res,
    };
    if let Err(why) = crate::policy::preview_allowed(device.access, shared.grants) {
        return error(403, &why);
    }
    let bytes = match body(req).await {
        Ok(bytes) => bytes,
        Err(res) => return *res,
    };
    let Ok(MintBody { port }) = serde_json::from_slice(&bytes) else {
        return error(400, "send {\"port\": <number>}");
    };
    let Some(port) = port_of(&port.to_string(), shared.port) else {
        return error(
            400,
            "a preview port is a number from 1 to 65535 other than this server's own",
        );
    };
    let now = shared.auth.now();
    let expires = (now + CAP_TTL).min(device.expires);
    match shared
        .previews
        .mint(&device, port, expires, device.cancel.clone(), now)
    {
        Some(cap) => {
            tracing::info!("preview opened: device {} port {port}", device.id);
            json_reply(200, json!({ "url": format!("/preview/{port}/{cap}/") }))
        }
        None => error(429, "too many previews open: wait for one to expire"),
    }
}

pub(crate) async fn handle(
    shared: &Arc<Shared>,
    place: Arc<Place>,
    req: Request<Incoming>,
) -> Response<Body> {
    let mut res = serve(shared, place, req).await;
    let headers = res.headers_mut();
    headers.insert("content-security-policy", value(SANDBOX));
    headers.insert("x-frame-options", value("DENY"));
    headers.insert("access-control-allow-origin", value("*"));
    headers.insert("referrer-policy", value("no-referrer"));
    headers.insert("x-content-type-options", value("nosniff"));
    headers.insert("cache-control", value("private, no-store"));
    res
}

fn plain(status: u16, message: &str) -> Response<Body> {
    lift(error(status, message))
}

async fn serve(shared: &Arc<Shared>, place: Arc<Place>, mut req: Request<Incoming>) -> Response<Body> {
    // The remote page itself must not load a preview as its own script, style or worker.
    if header(&req, "sec-fetch-site") == Some("same-origin")
        && !matches!(header(&req, "sec-fetch-dest"), Some("document" | "empty"))
    {
        return plain(403, "a preview cannot be loaded by this server's own pages");
    }
    let path = req.uri().path().to_string();
    let mut parts = path["/preview/".len()..].splitn(3, '/');
    let (port, cap, after) = (parts.next().unwrap_or_default(), parts.next(), parts.next());
    let Some(port) = port_of(port, shared.port) else {
        return plain(
            400,
            "a preview port is a number from 1 to 65535 other than this server's own",
        );
    };
    let Some(cap) = cap.filter(|cap| !cap.is_empty()) else {
        return plain(401, "a preview needs the link the page made for it");
    };
    let (device, expires, cap_cancel) = match shared.previews.lookup(cap, port, shared.auth.now()) {
        Ok(found) => found,
        Err(status) => {
            return plain(
                status,
                "that preview link is not valid: open the preview again from the page",
            );
        }
    };
    // Another process may have revoked the sign-in without this one's token being cancelled.
    if shared
        .expiry_of(&device)
        .await
        .is_none_or(|ends| ends <= shared.auth.now())
    {
        return plain(
            401,
            "that preview link is not valid: open the preview again from the page",
        );
    }
    // A preflight carries no credentials and is answered here.
    if req.method() == Method::OPTIONS && header(&req, "access-control-request-method").is_some() {
        let mut res = Response::new(empty());
        *res.status_mut() = StatusCode::NO_CONTENT;
        let headers = res.headers_mut();
        headers.insert("access-control-allow-methods", value("*"));
        headers.insert("access-control-allow-headers", value("*"));
        headers.insert("access-control-max-age", value("600"));
        return res;
    }
    if after.is_none() {
        let mut to = format!("{path}/");
        if let Some(query) = req.uri().query() {
            to = format!("{to}?{query}");
        }
        let mut res = Response::new(empty());
        *res.status_mut() = StatusCode::PERMANENT_REDIRECT;
        res.headers_mut().insert("location", value(&to));
        return res;
    }
    let Some(slot) = Previews::acquire(&shared.previews, &device.id) else {
        return plain(429, "too many preview connections open");
    };
    // Only a GET may upgrade.
    let left = expires.duration_since(shared.auth.now()).unwrap_or_default();
    let upgrade = *req.method() == Method::GET
        && header(&req, "upgrade").is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let client_side = upgrade.then(|| hyper::upgrade::on(&mut req));
    let after = after.unwrap_or_default().to_string();
    let (parts, incoming) = req.into_parts();
    let has_body = !matches!(parts.method, Method::GET | Method::HEAD)
        || parts
            .headers
            .get("content-length")
            .is_some_and(|v| v.as_bytes() != b"0");
    let mut out = Request::builder()
        .method(parts.method.clone())
        .uri(match parts.uri.query() {
            Some(query) => format!("/{after}?{query}"),
            None => format!("/{after}"),
        });
    for (name, v) in &parts.headers {
        if passes_request(name.as_str(), upgrade) {
            out = out.header(name, v);
        }
    }
    out = out.header("host", format!("127.0.0.1:{port}"));
    let Ok(out) = out.body(Limited::new(incoming, REQUEST_LIMIT)) else {
        return plain(400, "that request cannot be passed on");
    };
    let Some(stream) = connect(port).await else {
        return plain(502, "nothing is listening on that port of this machine");
    };
    let Ok((mut sender, conn)) =
        hyper::client::conn::http1::handshake::<_, Limited<Incoming>>(TokioIo::new(stream)).await
    else {
        return plain(502, "the server on that port did not answer as HTTP");
    };
    tokio::spawn(conn.with_upgrades());
    let wait = if has_body { HEADERS_WITH_BODY } else { HEADERS };
    let Ok(Ok(mut answer)) = tokio::time::timeout(wait, sender.send_request(out)).await else {
        return plain(502, "the server on that port did not answer in time");
    };
    let status = answer.status();
    let upgraded = status == StatusCode::SWITCHING_PROTOCOLS;
    let mut headers = hyper::HeaderMap::new();
    for (name, v) in answer.headers() {
        let n = name.as_str();
        if !passes_response(n, upgraded && upgrade) {
            continue;
        }
        // A redirect to a path of the server's own root stays under the preview.
        if n == "location"
            && let Ok(text) = v.to_str()
            && text.starts_with('/')
            && !text.starts_with("//")
        {
            let prefix = format!("/preview/{port}/{cap}");
            if !text.starts_with(&format!("{prefix}/")) {
                headers.append(name, value(&format!("{prefix}{text}")));
                continue;
            }
        }
        headers.append(name, v.clone());
    }
    if upgraded {
        let (Some(client), true) = (client_side, upgrade) else {
            return plain(502, "the server on that port upgraded a request that did not ask");
        };
        let upstream = hyper::upgrade::on(&mut answer);
        let stop = watch(shared, device, cap_cancel, left);
        tokio::spawn(async move {
            let _keep = (place, slot);
            let (Ok(client), Ok(upstream)) = (client.await, upstream.await) else {
                return;
            };
            splice(TokioIo::new(client), TokioIo::new(upstream), stop).await;
        });
        let mut res = Response::new(empty());
        *res.status_mut() = status;
        *res.headers_mut() = headers;
        return res;
    }
    let stop = watch(shared, device, cap_cancel, left);
    let inner = Limited::new(answer.into_body(), RESPONSE_LIMIT)
        .map_err(|e| -> BoxError { e })
        .boxed();
    let mut res = Response::new(
        Held {
            inner,
            stop: Box::pin(stop.clone().cancelled_owned()),
            _keep: (place, slot, stop.drop_guard()),
        }
        .boxed(),
    );
    *res.status_mut() = status;
    *res.headers_mut() = headers;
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

/// What the previewed server is told of a request: content and caching headers, `Accept*`,
/// `User-Agent` and, for a WebSocket, its handshake. Nothing that identifies the device or the
/// path the request came by (`Cookie`, `Authorization`, `Forwarded`, `X-Forwarded-*`, `Cf-*`).
fn passes_request(name: &str, upgrade: bool) -> bool {
    matches!(
        name,
        "content-type"
            | "content-length"
            | "content-encoding"
            | "accept"
            | "accept-encoding"
            | "accept-language"
            | "user-agent"
            | "cache-control"
            | "pragma"
            | "if-none-match"
            | "if-modified-since"
            | "if-match"
            | "if-unmodified-since"
            | "if-range"
            | "range"
    ) || (upgrade
        && matches!(
            name,
            "connection"
                | "upgrade"
                | "sec-websocket-key"
                | "sec-websocket-version"
                | "sec-websocket-protocol"
                | "sec-websocket-extensions"
        ))
}

/// What of an answer reaches the browser: `Content-*` (not the policy), caching, `Location`,
/// `Vary`, and the WebSocket handshake. Cookies, `Clear-Site-Data`, service-worker, reporting,
/// `Alt-Svc`, HSTS and upstream CSP or CORS headers are dropped.
fn passes_response(name: &str, upgrade: bool) -> bool {
    (name.starts_with("content-") && !name.starts_with("content-security-policy"))
        || matches!(
            name,
            "etag" | "last-modified" | "expires" | "location" | "vary" | "accept-ranges"
        )
        || (upgrade
            && matches!(
                name,
                "connection"
                    | "upgrade"
                    | "sec-websocket-accept"
                    | "sec-websocket-protocol"
                    | "sec-websocket-extensions"
            ))
}

/// Copies both ways until one side ends, `stop` is cancelled (the device signed out, the cap
/// expired, the server stopped) or nothing moved for [`SOCKET_IDLE`].
async fn splice<A, B>(mut a: A, mut b: B, stop: CancellationToken)
where
    A: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    B: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut from_a, mut from_b) = (vec![0u8; 16 * 1024], vec![0u8; 16 * 1024]);
    let idle = tokio::time::sleep(SOCKET_IDLE);
    tokio::pin!(idle);
    loop {
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = &mut idle => return,
            read = a.read(&mut from_a) => match read {
                Ok(n) if n > 0 => {
                    if !write(&mut b, &from_a[..n]).await { return }
                    idle.as_mut().reset(tokio::time::Instant::now() + SOCKET_IDLE);
                }
                _ => return,
            },
            read = b.read(&mut from_b) => match read {
                Ok(n) if n > 0 => {
                    if !write(&mut a, &from_b[..n]).await { return }
                    idle.as_mut().reset(tokio::time::Instant::now() + SOCKET_IDLE);
                }
                _ => return,
            },
        }
    }
}

async fn write<W: tokio::io::AsyncWrite + Unpin>(to: &mut W, bytes: &[u8]) -> bool {
    matches!(
        tokio::time::timeout(SOCKET_WRITE, to.write_all(bytes)).await,
        Ok(Ok(()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cap_works_for_its_port_until_it_expires_or_its_device_is_cancelled() {
        let previews = Previews::default();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let cancel = CancellationToken::new();
        let device = Device {
            id: "d".into(),
            access: crate::Access::Control,
            paired: now,
            expires: now + CAP_TTL,
            cancel: cancel.clone(),
        };
        let cap = previews
            .mint(&device, 5173, now + CAP_TTL, cancel.clone(), now)
            .unwrap();
        assert!(previews.lookup(&cap, 5173, now).is_ok());
        assert_eq!(previews.lookup(&cap, 3000, now).err(), Some(403));
        assert_eq!(previews.lookup("nope", 5173, now).err(), Some(401));
        assert_eq!(previews.lookup(&cap, 5173, now + CAP_TTL).err(), Some(401));
        cancel.cancel();
        assert_eq!(previews.lookup(&cap, 5173, now).err(), Some(401));
    }

    #[test]
    fn ports_are_digits_only() {
        assert_eq!(port_of("5173", 80), Some(5173));
        for bad in ["+80", "0", "65536", "", "80", "1e3", "-1", "007777"] {
            assert_eq!(port_of(bad, 80), None, "{bad}");
        }
    }
}
