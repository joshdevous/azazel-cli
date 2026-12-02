//! The server: binding, the accept loop, and what every request handler shares.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::account::Accounts;
use crate::auth::{Auth, Device};
use crate::limits::{Clock, Connections, PeerPermit, Peers, SystemClock, Window, since_epoch};
use crate::policy::Grants;
use crate::proxy::TrustedProxies;
use crate::ws::Keepalive;
use crate::{Access, Link, Login, Options, Sessions};

/// How long a connection may wait for its client to take what was written to it. A client that
/// asks and never reads would otherwise keep its place among the connections for ever.
const WRITE_STALL: Duration = Duration::from_secs(30);
/// How many ports from the configured one are tried when it is taken.
const PORT_TRIES: u16 = 10;
/// Sessions one device may start a minute.
const STARTS_A_MINUTE: usize = 10;

/// The address of a tunnel or proxy in front of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Public {
    /// `https://host[:port]`
    pub origin: String,
    /// `host[:port]`, as a `Host` header has it.
    pub host: String,
    pub https: bool,
}

pub(crate) fn parse_public(url: &str) -> Result<Public, String> {
    let bad = || format!("`{url}` is not an address such as https://remote.example.com");
    let (scheme, rest) = url.trim().split_once("://").ok_or_else(bad)?;
    let scheme = scheme.to_ascii_lowercase();
    let https = match scheme.as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(bad()),
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    // A browser leaves the default port out of `Host` and `Origin`, so the address must too.
    let host = host
        .strip_suffix(if https { ":443" } else { ":80" })
        .map(str::to_string)
        .unwrap_or(host);
    if host.is_empty() || host.contains('@') || host.contains(char::is_whitespace) {
        return Err(bad());
    }
    Ok(Public {
        origin: format!("{scheme}://{host}"),
        host,
        https,
    })
}

/// What the handlers of requests and sockets share.
/// Which devices have a transcription running, and how many run in all.
#[derive(Default)]
pub struct Transcribing(Arc<Mutex<Vec<String>>>);

/// A running transcription's place; dropping it frees the place.
pub struct Slot(Arc<Mutex<Vec<String>>>, String);

impl Transcribing {
    const SERVER: usize = 2;

    pub fn slot(&self, device: &str) -> Option<Slot> {
        let mut running = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if running.len() >= Self::SERVER || running.iter().any(|d| d == device) {
            return None;
        }
        running.push(device.to_string());
        Some(Slot(self.0.clone(), device.to_string()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut running = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = running.iter().position(|d| *d == self.1) {
            running.remove(at);
        }
    }
}

pub(crate) struct Shared {
    pub auth: Auth,
    /// Set when people sign in with an account instead of a pairing link.
    pub accounts: Option<Arc<Accounts>>,
    pub proxies: TrustedProxies,
    /// Whether the server speaks HTTPS itself.
    pub tls: bool,
    pub sessions: Arc<dyn Sessions>,
    pub grants: Grants,
    pub port: u16,
    pub bind: IpAddr,
    pub public: RwLock<Option<Public>>,
    pub connections: Arc<Mutex<Connections>>,
    /// Connections each client address holds.
    pub peers: Arc<Mutex<Peers>>,
    /// The sessions each device started lately.
    pub starts: Mutex<HashMap<String, Window>>,
    /// Transcriptions running now.
    pub transcribing: Transcribing,
    /// The shells browsers have open.
    pub terms: crate::term::Terms,
    /// The connections to previewed servers each device holds.
    pub previews: Arc<crate::preview::Previews>,
    /// Web push, when the server was given a place for its key.
    pub push: Option<Arc<crate::push::Push>>,
    pub cancel: CancellationToken,
    pub keepalive: Keepalive,
    /// How long a write may make no progress before the connection is dropped.
    pub write_stall: Duration,
}

impl Shared {
    /// The name of the cookie that carries the sign-in.
    pub fn cookie_name(&self) -> &'static str {
        if self.accounts.is_some() {
            "azazel_session"
        } else {
            "azazel_device"
        }
    }

    /// Whether a sign-in by a link or an account is the owner's: both are, as far as a device goes.
    /// The device a token is signed in as, if it is.
    pub async fn device(&self, token: &str) -> Option<Device> {
        match &self.accounts {
            Some(accounts) => {
                // The lookup may wait for the store's file lock: not on the runtime.
                let (accounts, token) = (accounts.clone(), token.to_string());
                let session = tokio::task::spawn_blocking(move || accounts.session(&token))
                    .await
                    .ok()
                    .flatten();
                session.map(|session| Device {
                    id: session.id,
                    access: Access::Control,
                    paired: session.created,
                    expires: session.expires,
                    cancel: session.cancel,
                })
            }
            None => self.auth.device(token),
        }
    }

    /// When the sign-in of `device` ends now: later than it said at the start when the session was
    /// used since. `None` when it is gone.
    pub async fn expiry_of(&self, device: &Device) -> Option<SystemTime> {
        match &self.accounts {
            Some(accounts) => {
                let (accounts, id) = (accounts.clone(), device.id.clone());
                tokio::task::spawn_blocking(move || accounts.expiry_of(&id))
                    .await
                    .ok()
                    .flatten()
            }
            None => Some(device.expires),
        }
    }

    /// The hosts this machine is reached by directly.
    fn local_hosts(&self) -> Vec<String> {
        let mut hosts = vec![
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
            format!("[::1]:{}", self.port),
        ];
        if !self.bind.is_unspecified() {
            hosts.push(SocketAddr::new(self.bind, self.port).to_string());
        }
        hosts
    }

    fn public(&self) -> Option<Public> {
        self.public.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whether a `Host` header names this server. Anything else may be a page of another site
    /// that was made to resolve to this machine.
    pub fn host_ok(&self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        self.local_hosts().contains(&host) || self.public().is_some_and(|public| public.host == host)
    }

    /// Whether the sign-in cookie of a request to `host` is `Secure`: the server speaks https
    /// itself, a trusted proxy said the client did, or the https public address is the server's
    /// name. With accounts, that address is the only name a browser may use, so whatever `Host`
    /// the proxy passes on, the browser is on https; a link-paired server keeps the per-host rule,
    /// as its loopback hosts stay open to the person at the machine.
    pub fn secure(&self, host: &str, forwarded_https: bool) -> bool {
        self.tls
            || forwarded_https
            || self
                .public()
                .is_some_and(|public| public.https && (self.accounts.is_some() || public.host == host))
    }

    /// Whether browsers reach this server over https: it speaks TLS itself, or its public address
    /// is https (a proxy terminates it).
    pub fn speaks_https(&self) -> bool {
        self.tls || self.public().is_some_and(|public| public.https)
    }

    /// Whether an `Origin` header is one of this server's own pages. With accounts and a public
    /// address, that address is the only page: the local ones are for `/health` and the person at
    /// the machine, not for a browser.
    pub fn origin_ok(&self, origin: &str) -> bool {
        let origin = origin.trim().to_ascii_lowercase();
        let public = self.public();
        if self.accounts.is_some()
            && let Some(public) = &public
        {
            return public.origin == origin;
        }
        let scheme = if self.tls { "https" } else { "http" };
        self.local_hosts()
            .iter()
            .any(|host| origin == format!("{scheme}://{host}"))
            || public.is_some_and(|public| public.origin == origin)
    }

    /// Where the page of this server is: the tunnel when there is one.
    pub fn origin(&self) -> String {
        match self.public() {
            Some(public) => public.origin,
            None => format!("http://{}", SocketAddr::new(self.bind, self.port)),
        }
    }

    /// Counts a session `device` starts, or says it has started enough for now.
    pub fn may_start(&self, device: &str) -> bool {
        let now = since_epoch(self.auth.now());
        let mut starts = self.starts.lock().unwrap_or_else(|e| e.into_inner());
        starts.retain(|_, window| !window.is_idle(now));
        let window = starts
            .entry(device.to_string())
            .or_insert_with(|| Window::new(std::time::Duration::from_secs(60), STARTS_A_MINUTE));
        if !window.open(now) {
            return false;
        }
        window.record(now);
        true
    }

    pub fn link(&self, access: Access, origin: &str) -> Link {
        let (secret, expires) = self.auth.mint_link(access);
        Link {
            url: format!("{origin}/#pair={secret}"),
            access,
            expires: rfc3339(expires),
        }
    }
}

pub(crate) fn rfc3339(time: SystemTime) -> String {
    jiff::Timestamp::try_from(time)
        .map(|timestamp| timestamp.to_string())
        .unwrap_or_default()
}

pub struct Server {
    shared: Arc<Shared>,
    addr: SocketAddr,
    task: JoinHandle<()>,
}

impl Server {
    /// Binds the port of `options` (or the next nine when it is taken) and starts serving.
    pub async fn start(options: Options, sessions: Arc<dyn Sessions>) -> io::Result<Server> {
        Server::start_with_clock(
            options,
            sessions,
            Arc::new(SystemClock),
            Keepalive::default(),
            WRITE_STALL,
        )
        .await
    }

    /// Like [`Server::start`], with its own time a client may leave an answer unread. For tests.
    #[doc(hidden)]
    pub async fn start_with_write_stall(
        options: Options,
        sessions: Arc<dyn Sessions>,
        write_stall: Duration,
    ) -> io::Result<Server> {
        Server::start_with_clock(
            options,
            sessions,
            Arc::new(SystemClock),
            Keepalive::default(),
            write_stall,
        )
        .await
    }

    /// Like [`Server::start`], with its own timing for the pings that find a vanished client:
    /// one every `ping_every`, and the socket is closed when nothing came `answer_within` after it.
    /// For tests, which cannot wait for the real ones.
    #[doc(hidden)]
    pub async fn start_with_pings(
        options: Options,
        sessions: Arc<dyn Sessions>,
        ping_every: Duration,
        answer_within: Duration,
    ) -> io::Result<Server> {
        let keepalive = Keepalive {
            every: ping_every,
            wait: answer_within,
        };
        Server::start_with_clock(options, sessions, Arc::new(SystemClock), keepalive, WRITE_STALL).await
    }

    pub(crate) async fn start_with_clock(
        options: Options,
        sessions: Arc<dyn Sessions>,
        clock: Arc<dyn Clock>,
        keepalive: Keepalive,
        write_stall: Duration,
    ) -> io::Result<Server> {
        let public = match options.public_url.as_deref().filter(|url| !url.trim().is_empty()) {
            Some(url) => Some(parse_public(url).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?),
            None => None,
        };
        let proxies = TrustedProxies::parse(&options.trusted_proxies)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let accounts = match options.login {
            Login::Accounts(accounts) => Some(accounts),
            Login::Pairing => None,
        };
        // Without a name for the server, the checks of `Host` and `Origin` could only compare the
        // address the client typed with itself.
        if accounts.is_some() && !options.bind.is_loopback() && public.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "binding {} needs `[serve] public_url` (the address people reach the server at, such as \
                     https://azazel.example.com), so that the `Host` and `Origin` of requests can be checked",
                    options.bind
                ),
            ));
        }
        let tries = if options.port == 0 { 1 } else { PORT_TRIES };
        let mut last = None;
        let mut bound = None;
        for step in 0..tries {
            let Some(port) = options.port.checked_add(step) else {
                break;
            };
            match TcpListener::bind((options.bind, port)).await {
                Ok(listener) => {
                    bound = Some(listener);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        let Some(listener) = bound else {
            return Err(last.unwrap_or_else(|| io::Error::other("no port to listen on")));
        };
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            auth: Auth::new(clock, options.link_ttl, options.device_ttl),
            accounts,
            proxies,
            tls: options.tls.is_some(),
            sessions,
            grants: Grants {
                allow_bypass: options.allow_bypass,
                full_access: options.full_access,
                view_browser: options.view_browser,
                view_files: options.view_files,
                gated: options.gated,
            },
            port: addr.port(),
            bind: options.bind,
            public: RwLock::new(public),
            connections: Arc::new(Mutex::new(Connections::default())),
            peers: Arc::new(Mutex::new(Peers::default())),
            starts: Mutex::new(HashMap::new()),
            transcribing: Transcribing::default(),
            terms: crate::term::Terms::default(),
            previews: Arc::default(),
            push: options
                .push_dir
                .as_deref()
                .and_then(|dir| match crate::push::Push::open(dir) {
                    Ok(push) => Some(Arc::new(push)),
                    Err(e) => {
                        tracing::warn!("web push is off: {e}");
                        None
                    }
                }),
            cancel: CancellationToken::new(),
            keepalive,
            write_stall,
        });
        if let Some(push) = shared.push.clone() {
            crate::push::watch(shared.clone(), push);
        }
        let acceptor = options.tls.map(tokio_rustls::TlsAcceptor::from);
        let task = tokio::spawn(accept(listener, shared.clone(), acceptor));
        if let Some(accounts) = shared.accounts.clone() {
            // Another process (`azazel serve sessions --revoke-all`) may sign sessions out: notice it,
            // so that their sockets close.
            let cancel = shared.cancel.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(2));
                loop {
                    tokio::select! {
                        _ = cancel.cancelled() => return,
                        _ = tick.tick() => {
                            let accounts = accounts.clone();
                            let _ = tokio::task::spawn_blocking(move || accounts.refresh()).await;
                        }
                    }
                }
            });
        }
        Ok(Server { shared, addr, task })
    }

    /// The port it listens on, which is not the one asked for when that was taken or 0.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The addresses it can be reached at: the local one, and the public one when set.
    pub fn urls(&self) -> Vec<String> {
        let scheme = if self.shared.tls { "https" } else { "http" };
        let mut urls = vec![format!("{scheme}://{}", self.addr)];
        if let Some(public) = self.shared.public() {
            urls.push(public.origin);
        }
        urls
    }

    /// Accepts the address of a tunnel or proxy that now leads here: links point to it, and its
    /// host and origin are accepted from now on.
    pub fn set_public_url(&self, url: &str) -> Result<(), String> {
        let public = parse_public(url)?;
        *self.shared.public.write().unwrap_or_else(|e| e.into_inner()) = Some(public);
        Ok(())
    }

    /// A new single-use link, for the public address when there is one.
    pub fn link(&self, access: Access) -> Link {
        self.shared.link(access, &self.shared.origin())
    }

    /// Signs every device out and voids every link.
    pub fn revoke_all(&self) {
        self.shared.auth.revoke_all();
        if let Some(push) = &self.shared.push {
            push.clear();
        }
    }

    /// How many devices are subscribed to web push. For tests.
    #[doc(hidden)]
    pub fn push_subscriptions(&self) -> usize {
        self.shared.push.as_ref().map_or(0, |push| push.count())
    }

    /// Stops accepting, closes every socket and waits until that is done.
    pub async fn shutdown(self) {
        self.shared.cancel.cancel();
        let _ = self.task.await;
    }
}

/// Connections open at once, sockets included; one more is closed at once.
pub(crate) const MAX_CONNECTIONS: usize = 1024;

/// The places one connection takes: one of the [`MAX_CONNECTIONS`] and one of its address's. The
/// task of an upgraded WebSocket holds a clone, so that a socket counts for as long as it is open
/// and not only until the upgrade.
pub(crate) struct Place {
    _slot: tokio::sync::OwnedSemaphorePermit,
    _peer: Option<PeerPermit>,
}

async fn accept(listener: TcpListener, shared: Arc<Shared>, acceptor: Option<tokio_rustls::TlsAcceptor>) {
    let places = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    loop {
        let accepted = tokio::select! {
            _ = shared.cancel.cancelled() => return,
            accepted = listener.accept() => accepted,
        };
        let Ok((stream, peer)) = accepted else {
            // A connection that was reset before it was accepted, or no file handles left: try again.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        };
        let Ok(slot) = places.clone().try_acquire_owned() else {
            continue;
        };
        let peer = peer.ip();
        // Behind a proxy of ours every client has the proxy's address: only the proxy's own limit
        // would apply to all of them, so the proxy is not counted.
        let counted = if shared.proxies.trusts(peer) {
            None
        } else {
            let Some(held) = Peers::acquire(&shared.peers, peer.to_canonical()) else {
                continue;
            };
            Some(held)
        };
        let place = Arc::new(Place {
            _slot: slot,
            _peer: counted,
        });
        let (shared, acceptor) = (shared.clone(), acceptor.clone());
        tokio::spawn(async move {
            match acceptor {
                None => serve(stream, shared, peer, place).await,
                Some(acceptor) => {
                    let handshake = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(stream));
                    if let Ok(Ok(stream)) = handshake.await {
                        serve(stream, shared, peer, place).await;
                    }
                }
            }
        });
    }
}

async fn serve<S>(stream: S, shared: Arc<Shared>, peer: IpAddr, place: Arc<Place>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let cancel = shared.cancel.clone();
    let stall = shared.write_stall;
    let service = service_fn(move |req| {
        let (shared, place) = (shared.clone(), place.clone());
        async move { Ok::<_, std::convert::Infallible>(crate::http::handle(shared, peer, place, req).await) }
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(std::time::Duration::from_secs(10))
        .serve_connection(TokioIo::new(Stalled::new(stream, stall)), service)
        .with_upgrades();
    tokio::select! {
        _ = cancel.cancelled() => {}
        _ = connection => {}
    }
}

/// A stream whose writes fail when they make no progress for `limit`: the client is not reading.
struct Stalled<S> {
    inner: S,
    limit: Duration,
    /// Runs while a write waits.
    timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
}

impl<S> Stalled<S> {
    fn new(inner: S, limit: Duration) -> Stalled<S> {
        Stalled {
            inner,
            limit,
            timer: None,
        }
    }

    /// Passes on the result of a write, and times the wait when there is one.
    fn timed<T>(
        &mut self,
        cx: &mut std::task::Context<'_>,
        result: std::task::Poll<io::Result<T>>,
    ) -> std::task::Poll<io::Result<T>> {
        use std::task::Poll;
        if result.is_ready() {
            self.timer = None;
            return result;
        }
        let limit = self.limit;
        let timer = self
            .timer
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        match timer.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the client does not read",
            ))),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for Stalled<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for Stalled<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<io::Result<usize>> {
        let result = std::pin::Pin::new(&mut self.inner).poll_write(cx, buf);
        self.timed(cx, result)
    }

    fn poll_write_vectored(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> std::task::Poll<io::Result<usize>> {
        let result = std::pin::Pin::new(&mut self.inner).poll_write_vectored(cx, bufs);
        self.timed(cx, result)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        let result = std::pin::Pin::new(&mut self.inner).poll_flush(cx);
        self.timed(cx, result)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        let result = std::pin::Pin::new(&mut self.inner).poll_shutdown(cx);
        self.timed(cx, result)
    }
}
