//! The server with `Login::Accounts`: signing in, what a wrong guess costs, where a request must say
//! it comes from, and what revoking a session does to its sockets. The clock of the account store is
//! the test's, so that the lockout is crossed without waiting for it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use azazel_remote::{Accounts, Clock, Login, Server};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::common::{Answer, Fake, close_code, connect, exchange, next_json, options, request};

const USER: &str = "owner";
const PASSWORD: &str = "correct horse battery";

/// A clock that moves only when the test says.
struct Moved(Mutex<SystemTime>);

impl Moved {
    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

impl Clock for Moved {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap()
    }
}

struct Hosted {
    server: Server,
    clock: Arc<Moved>,
    accounts: Arc<Accounts>,
    _dir: tempfile::TempDir,
}

impl Hosted {
    fn port(&self) -> u16 {
        self.server.port()
    }
}

async fn hosted(proxies: &[&str]) -> Hosted {
    hosted_with(|options| options.trusted_proxies = proxies.iter().map(|p| p.to_string()).collect()).await
}

async fn hosted_with(change: impl FnOnce(&mut azazel_remote::Options)) -> Hosted {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(Moved(Mutex::new(
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
    )));
    let accounts = Arc::new(Accounts::open(dir.path(), clock.clone(), Duration::from_secs(86_400)).unwrap());
    assert!(accounts.seed(USER, PASSWORD).unwrap());
    let (fake, _) = Fake::new();
    let mut opts = azazel_remote::Options {
        login: Login::Accounts(accounts.clone()),
        ..options()
    };
    change(&mut opts);
    let server = Server::start(opts, fake).await.unwrap();
    Hosted {
        server,
        clock,
        accounts,
        _dir: dir,
    }
}

/// A sign-in as a page makes it: with its origin.
async fn login(h: &Hosted, user: &str, password: &str, extra: &[(&str, &str)]) -> Answer {
    let origin = format!("http://127.0.0.1:{}", h.port());
    let mut headers = vec![("X-Azazel", "1"), ("Origin", origin.as_str())];
    headers.extend_from_slice(extra);
    let body = serde_json::json!({ "user": user, "password": password, "bearer": true }).to_string();
    request(h.port(), "POST", "/api/login", &headers, &body).await
}

async fn token(h: &Hosted) -> String {
    let answer = login(h, USER, PASSWORD, &[]).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    answer.json()["token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn signing_in_gives_a_cookie_that_opens_the_api() {
    let h = hosted(&[]).await;
    let origin = format!("http://127.0.0.1:{}", h.port());
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let answer = request(
        h.port(),
        "POST",
        "/api/login",
        &[("X-Azazel", "1"), ("Origin", &origin)],
        &body,
    )
    .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let cookie = &answer.headers["set-cookie"];
    assert!(cookie.starts_with("azazel_session="), "{cookie}");
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    let pair = cookie.split(';').next().unwrap();
    let me = request(h.port(), "GET", "/api/account", &[("Cookie", pair)], "").await;
    assert_eq!(me.status, 200);
    assert_eq!(me.json()["user"], USER);
    let anonymous = request(h.port(), "GET", "/api/account", &[], "").await;
    assert_eq!(anonymous.status, 401);
}

#[tokio::test]
async fn a_wrong_user_and_a_wrong_password_get_the_same_answer() {
    let h = hosted(&[]).await;
    let wrong_user = login(&h, "somebody", PASSWORD, &[]).await;
    let wrong_password = login(&h, USER, "not the password at all", &[]).await;
    assert_eq!(wrong_user.status, 401);
    assert_eq!(wrong_user.status, wrong_password.status);
    assert_eq!(wrong_user.body, wrong_password.body);
}

#[tokio::test]
async fn ten_failures_in_a_row_lock_that_address_and_not_the_owner() {
    // Behind a proxy of ours, each client is told apart.
    let h = hosted(&["127.0.0.1"]).await;
    let guesser = [("X-Forwarded-For", "10.1.1.1")];
    // Five a minute are all one address may make: the second five come a minute later.
    for round in 0..2 {
        for _ in 0..5 {
            assert_eq!(login(&h, USER, "wrong wrong wrong", &guesser).await.status, 401);
        }
        if round == 0 {
            h.clock.advance(Duration::from_secs(61));
        }
    }
    h.clock.advance(Duration::from_secs(61));
    let locked = login(&h, USER, PASSWORD, &guesser).await;
    assert_eq!(locked.status, 429, "{}", locked.text());
    assert!(locked.headers.contains_key("retry-after"));
    let owner = login(&h, USER, PASSWORD, &[("X-Forwarded-For", "10.2.2.2")]).await;
    assert_eq!(owner.status, 200, "{}", owner.text());
    h.clock.advance(Duration::from_secs(15 * 60));
    assert_eq!(login(&h, USER, PASSWORD, &guesser).await.status, 200);
}

#[tokio::test]
async fn one_address_may_fail_five_times_a_minute() {
    let h = hosted(&[]).await;
    for _ in 0..5 {
        assert_eq!(login(&h, USER, "wrong wrong wrong", &[]).await.status, 401);
    }
    // Even the right password waits.
    assert_eq!(login(&h, USER, PASSWORD, &[]).await.status, 429);
    h.clock.advance(Duration::from_secs(61));
    assert_eq!(login(&h, USER, PASSWORD, &[]).await.status, 200);
}

#[tokio::test]
async fn a_request_that_changes_something_must_say_where_it_comes_from() {
    let h = hosted(&[]).await;
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let no_origin = request(h.port(), "POST", "/api/login", &[("X-Azazel", "1")], &body).await;
    assert_eq!(no_origin.status, 403);
    assert!(!no_origin.headers.contains_key("set-cookie"));
    let other = request(
        h.port(),
        "POST",
        "/api/login",
        &[("X-Azazel", "1"), ("Origin", "https://evil.example")],
        &body,
    )
    .await;
    assert_eq!(other.status, 403);
    // The cookie of a signed-in browser does not make up for it either.
    let token = token(&h).await;
    let cookie = format!("azazel_session={token}");
    let delete = request(
        h.port(),
        "DELETE",
        "/api/account/sessions",
        &[("X-Azazel", "1"), ("Cookie", &cookie)],
        "",
    )
    .await;
    assert_eq!(delete.status, 403);
    assert_eq!(h.accounts.sessions().len(), 1);
}

#[tokio::test]
async fn a_websocket_upgrade_without_an_origin_is_refused() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let mut upgrade = format!("ws://127.0.0.1:{}/api/ws/s1", h.port())
        .into_client_request()
        .unwrap();
    upgrade
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let refused = tokio_tungstenite::connect_async(upgrade).await.unwrap_err();
    assert!(
        matches!(&refused, tokio_tungstenite::tungstenite::Error::Http(res) if res.status() == 403),
        "{refused:?}"
    );
    // With its origin the same request gets in.
    let mut socket = connect(h.port(), "s1", Some(&token)).await;
    assert_eq!(next_json(&mut socket).await["type"], "hello");
}

#[tokio::test]
async fn there_are_no_pairing_routes_with_an_account() {
    let h = hosted(&[]).await;
    let origin = format!("http://127.0.0.1:{}", h.port());
    let headers = [("X-Azazel", "1"), ("Origin", origin.as_str())];
    for (method, path) in [
        ("POST", "/api/pair"),
        ("POST", "/api/links"),
        ("GET", "/api/devices"),
    ] {
        assert_eq!(
            request(h.port(), method, path, &headers, "{}").await.status,
            404,
            "{path}"
        );
    }
    let setup = request(h.port(), "GET", "/api/setup", &[], "").await.json();
    assert_eq!(setup["exists"], true);
}

#[tokio::test]
async fn forwarded_for_is_believed_only_from_a_trusted_proxy() {
    // Not trusted: a client that names other addresses is still the one it is, and runs out.
    let plain = hosted(&[]).await;
    for n in 0..5 {
        let hop = format!("10.9.9.{n}");
        login(&plain, USER, "wrong wrong wrong", &[("X-Forwarded-For", &hop)]).await;
    }
    let limited = login(&plain, USER, PASSWORD, &[("X-Forwarded-For", "10.8.8.8")]).await;
    assert_eq!(limited.status, 429);

    // Trusted (the test connects from 127.0.0.1): each client has a count of its own.
    let behind = hosted(&["127.0.0.1"]).await;
    for _ in 0..5 {
        login(
            &behind,
            USER,
            "wrong wrong wrong",
            &[("X-Forwarded-For", "10.9.9.9")],
        )
        .await;
    }
    assert_eq!(
        login(&behind, USER, PASSWORD, &[("X-Forwarded-For", "10.9.9.9")])
            .await
            .status,
        429
    );
    let other = login(&behind, USER, PASSWORD, &[("X-Forwarded-For", "10.8.8.8")]).await;
    assert_eq!(other.status, 200, "{}", other.text());
    // What the proxy recorded is what the list of sessions shows.
    assert_eq!(h_addresses(&behind), vec!["10.8.8.8".to_string()]);
}

fn h_addresses(h: &Hosted) -> Vec<String> {
    h.accounts.sessions().into_iter().map(|s| s.address).collect()
}

#[tokio::test]
async fn revoking_a_session_closes_its_open_socket() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let mut socket = connect(h.port(), "s1", Some(&token)).await;
    next_json(&mut socket).await;
    let listed = request(
        h.port(),
        "GET",
        "/api/account/sessions",
        &[("Authorization", &format!("Bearer {token}"))],
        "",
    )
    .await
    .json();
    let id = listed["sessions"][0]["id"].as_str().unwrap().to_string();
    let origin = format!("http://127.0.0.1:{}", h.port());
    let revoked = request(
        h.port(),
        "DELETE",
        &format!("/api/account/sessions/{id}"),
        &[
            ("X-Azazel", "1"),
            ("Origin", &origin),
            ("Authorization", &format!("Bearer {token}")),
        ],
        "",
    )
    .await;
    assert_eq!(revoked.status, 204);
    assert_eq!(close_code(&mut socket).await, 4401);
    let again = request(
        h.port(),
        "GET",
        "/api/account",
        &[("Authorization", &format!("Bearer {token}"))],
        "",
    )
    .await;
    assert_eq!(again.status, 401);
}

/// A self-signed certificate for `localhost` in two files of `dir`, and the client config that trusts it.
fn certificate(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf, Arc<rustls::ClientConfig>) {
    let signed = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    std::fs::write(&cert, signed.cert.pem()).unwrap();
    std::fs::write(&key, signed.signing_key.serialize_pem()).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(signed.cert.der().clone()).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    (cert, key, Arc::new(client))
}

async fn https(
    port: u16,
    client: &Arc<rustls::ClientConfig>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answer {
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
    let stream = tokio_rustls::TlsConnector::from(client.clone())
        .connect(name, tcp)
        .await
        .unwrap();
    exchange(stream, port, method, path, headers, body).await
}

#[tokio::test]
async fn over_tls_without_a_public_address_the_https_origin_of_the_server_is_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let (cert, key, client) = certificate(dir.path());
    let config = azazel_remote::server_config(&cert, &key).unwrap();
    let h = hosted_with(|options| options.tls = Some(config)).await;
    let origin = format!("https://127.0.0.1:{}", h.port());
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let headers = [("X-Azazel", "1"), ("Origin", origin.as_str())];
    let signed = https(h.port(), &client, "POST", "/api/login", &headers, &body).await;
    assert_eq!(signed.status, 200, "{}", signed.text());
    let cookie = signed.headers["set-cookie"].clone();
    assert!(cookie.contains("; Secure"), "{cookie}");
    let pair = cookie.split(';').next().unwrap().to_string();
    // A POST that rides on the cookie works with the https origin.
    let mut with_cookie = headers.to_vec();
    with_cookie.push(("Cookie", pair.as_str()));
    let posted = https(h.port(), &client, "POST", "/api/folders", &with_cookie, "{}").await;
    assert_eq!(posted.status, 200, "{}", posted.text());
    // The plain-http origin is not this server's page.
    let plain = format!("http://127.0.0.1:{}", h.port());
    let wrong = [
        ("X-Azazel", "1"),
        ("Origin", plain.as_str()),
        ("Cookie", pair.as_str()),
    ];
    assert_eq!(
        https(h.port(), &client, "POST", "/api/folders", &wrong, "{}")
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn binding_beyond_loopback_needs_a_public_address() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = Arc::new(
        Accounts::open(
            dir.path(),
            Arc::new(azazel_remote::SystemClock),
            Duration::from_secs(60),
        )
        .unwrap(),
    );
    let (fake, _) = Fake::new();
    let refused = Server::start(
        azazel_remote::Options {
            login: Login::Accounts(accounts),
            bind: "0.0.0.0".parse().unwrap(),
            ..options()
        },
        fake,
    )
    .await
    .err()
    .expect("a server on every address with no public_url");
    assert!(refused.to_string().contains("public_url"), "{refused}");
}

#[tokio::test]
async fn with_a_public_address_that_is_the_only_origin() {
    let h = hosted_with(|options| options.public_url = Some("https://azazel.example.com:443".into())).await;
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let local = format!("http://127.0.0.1:{}", h.port());
    let refused = request(
        h.port(),
        "POST",
        "/api/login",
        &[("X-Azazel", "1"), ("Origin", &local)],
        &body,
    )
    .await;
    assert_eq!(refused.status, 403);
    // The default port is left out by browsers, so it is left out of the address too.
    let signed = request(
        h.port(),
        "POST",
        "/api/login",
        &[
            ("X-Azazel", "1"),
            ("Origin", "https://azazel.example.com"),
            ("Host", "azazel.example.com"),
        ],
        &body,
    )
    .await;
    assert_eq!(signed.status, 200, "{}", signed.text());
    assert!(signed.headers["set-cookie"].contains("; Secure"));
    // `/health` still answers on the local address.
    assert_eq!(request(h.port(), "GET", "/health", &[], "").await.status, 200);
}

#[tokio::test]
async fn a_session_in_use_gets_its_cookie_again_with_the_new_lifetime() {
    let h = hosted(&[]).await;
    let origin = format!("http://127.0.0.1:{}", h.port());
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let signed = request(
        h.port(),
        "POST",
        "/api/login",
        &[("X-Azazel", "1"), ("Origin", &origin)],
        &body,
    )
    .await;
    let pair = signed.headers["set-cookie"]
        .split(';')
        .next()
        .unwrap()
        .to_string();
    // The session lasts a day: it is renewed after half of it, not before.
    h.clock.advance(Duration::from_secs(6 * 3600));
    let early = request(h.port(), "GET", "/api/account", &[("Cookie", &pair)], "").await;
    assert_eq!(early.status, 200);
    assert!(!early.headers.contains_key("set-cookie"));
    h.clock.advance(Duration::from_secs(7 * 3600));
    let renewed = request(h.port(), "GET", "/api/account", &[("Cookie", &pair)], "").await;
    assert_eq!(renewed.status, 200);
    let cookie = &renewed.headers["set-cookie"];
    assert!(
        cookie.starts_with(&pair) && cookie.contains("Max-Age="),
        "{cookie}"
    );
    let again = request(h.port(), "GET", "/api/account", &[("Cookie", &pair)], "").await;
    assert!(!again.headers.contains_key("set-cookie"));
}

#[tokio::test]
async fn a_cookie_with_an_empty_or_junk_authorization_and_no_origin_is_refused() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let cookie = format!("azazel_session={token}");
    for authorization in ["", "Basic abc", "Bearer", "bearer x"] {
        let refused = request(
            h.port(),
            "DELETE",
            "/api/account/sessions",
            &[
                ("X-Azazel", "1"),
                ("Cookie", &cookie),
                ("Authorization", authorization),
            ],
            "",
        )
        .await;
        assert_eq!(refused.status, 403, "{authorization:?}");
    }
    assert_eq!(h.accounts.sessions().len(), 1);
}

#[tokio::test]
async fn a_websocket_on_a_cookie_needs_an_origin_of_this_server() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let cookie = format!("azazel_session={token}");
    for origin in [None, Some("https://evil.example")] {
        let mut upgrade = format!("ws://127.0.0.1:{}/api/ws/s1", h.port())
            .into_client_request()
            .unwrap();
        upgrade.headers_mut().insert("cookie", cookie.parse().unwrap());
        if let Some(origin) = origin {
            upgrade.headers_mut().insert("origin", origin.parse().unwrap());
        }
        let refused = tokio_tungstenite::connect_async(upgrade).await.unwrap_err();
        assert!(
            matches!(&refused, tokio_tungstenite::tungstenite::Error::Http(res) if res.status() == 403),
            "{origin:?}: {refused:?}"
        );
    }
}

#[tokio::test]
async fn the_cookie_is_secure_behind_a_trusted_proxy_that_speaks_https() {
    let h = hosted(&["127.0.0.1"]).await;
    let origin = format!("http://127.0.0.1:{}", h.port());
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let headers = |proto: &'static str| {
        [
            ("X-Azazel", "1"),
            ("Origin", origin.as_str()),
            ("X-Forwarded-Proto", proto),
        ]
    };
    let secure = request(h.port(), "POST", "/api/login", &headers("https"), &body).await;
    assert!(secure.headers["set-cookie"].contains("; Secure"));
    let plain = request(h.port(), "POST", "/api/login", &headers("http"), &body).await;
    assert!(!plain.headers["set-cookie"].contains("Secure"));
    // From a peer that is not a proxy of ours the header means nothing.
    let direct = hosted(&[]).await;
    let origin = format!("http://127.0.0.1:{}", direct.port());
    let forged = request(
        direct.port(),
        "POST",
        "/api/login",
        &[
            ("X-Azazel", "1"),
            ("Origin", &origin),
            ("X-Forwarded-Proto", "https"),
        ],
        &body,
    )
    .await;
    assert!(!forged.headers["set-cookie"].contains("Secure"));
}

#[tokio::test]
async fn with_an_https_public_address_every_cookie_is_secure_whatever_host_the_proxy_passes() {
    let h = hosted_with(|options| {
        options.public_url = Some("https://azazel.example.com".into());
        options.trusted_proxies = vec!["127.0.0.1".into()];
    })
    .await;
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    // A proxy that passes the loopback host and says nothing of the scheme.
    let origin = "https://azazel.example.com";
    let signed = request(
        h.port(),
        "POST",
        "/api/login",
        &[("X-Azazel", "1"), ("Origin", origin)],
        &body,
    )
    .await;
    assert_eq!(signed.status, 200);
    assert!(
        signed.headers["set-cookie"].contains("; Secure"),
        "{:?}",
        signed.headers
    );
    assert_eq!(signed.headers["strict-transport-security"], "max-age=31536000");
    // Over plain http there is none: a browser would remember a promise the server cannot keep.
    let plain = hosted(&[]).await;
    let health = request(plain.port(), "GET", "/health", &[], "").await;
    assert!(!health.headers.contains_key("strict-transport-security"));
}

#[tokio::test]
async fn a_due_cookie_is_renewed_only_by_a_request_that_passed_the_checks_and_is_not_cacheable() {
    let h = hosted(&[]).await;
    let origin = format!("http://127.0.0.1:{}", h.port());
    let body = serde_json::json!({ "user": USER, "password": PASSWORD }).to_string();
    let signed = request(
        h.port(),
        "POST",
        "/api/login",
        &[("X-Azazel", "1"), ("Origin", &origin)],
        &body,
    )
    .await;
    let pair = signed.headers["set-cookie"]
        .split(';')
        .next()
        .unwrap()
        .to_string();
    h.clock.advance(Duration::from_secs(13 * 3600));
    // A file of the build that a shared cache may keep never carries the cookie.
    let asset = request(
        h.port(),
        "GET",
        "/_app/immutable/missing.js",
        &[("Cookie", &pair)],
        "",
    )
    .await;
    assert!(!asset.headers.contains_key("set-cookie"));
    // A request for another host, or from another origin, does not move the session.
    let wrong_host = request(
        h.port(),
        "GET",
        "/api/account",
        &[("Cookie", &pair), ("Host", "evil.example.com")],
        "",
    )
    .await;
    assert_eq!(wrong_host.status, 421);
    assert!(!wrong_host.headers.contains_key("set-cookie"));
    let wrong_origin = request(
        h.port(),
        "GET",
        "/api/account",
        &[("Cookie", &pair), ("Origin", "http://evil.example.com")],
        "",
    )
    .await;
    assert_eq!(wrong_origin.status, 403);
    assert!(!wrong_origin.headers.contains_key("set-cookie"));
    // The renewal was still due: the document carries it, and no cache may keep that answer.
    let document = request(h.port(), "GET", "/", &[("Cookie", &pair)], "").await;
    assert_eq!(document.status, 200);
    assert!(document.headers["set-cookie"].starts_with(&pair));
    assert_eq!(document.headers["cache-control"], "no-store");
}

/// `POST /api/account/password` as a page makes it.
async fn change(h: &Hosted, token: &str, old: &str, new: &str) -> Answer {
    let origin = format!("http://127.0.0.1:{}", h.port());
    let bearer = format!("Bearer {token}");
    let body = serde_json::json!({ "old": old, "new": new }).to_string();
    request(
        h.port(),
        "POST",
        "/api/account/password",
        &[("X-Azazel", "1"), ("Origin", &origin), ("Authorization", &bearer)],
        &body,
    )
    .await
}

async fn account_status(h: &Hosted, token: &str) -> u16 {
    let bearer = format!("Bearer {token}");
    request(h.port(), "GET", "/api/account", &[("Authorization", &bearer)], "")
        .await
        .status
}

#[tokio::test]
async fn changing_the_password_over_http_keeps_the_callers_session_and_signs_the_others_out() {
    let h = hosted(&["127.0.0.1"]).await;
    let mine = login(&h, USER, PASSWORD, &[("X-Forwarded-For", "10.1.1.1")]).await;
    let mine = mine.json()["token"].as_str().unwrap().to_string();
    let other = login(&h, USER, PASSWORD, &[("X-Forwarded-For", "10.1.1.2")]).await;
    let other = other.json()["token"].as_str().unwrap().to_string();
    let done = change(&h, &mine, PASSWORD, "a new long password").await;
    assert_eq!(done.status, 200, "{}", done.text());
    // The caller is signed in again with a new token; the old one is gone with the others.
    let renewed = done.json()["token"].as_str().unwrap().to_string();
    assert_ne!(renewed, mine);
    assert_eq!(account_status(&h, &mine).await, 401);
    assert_eq!(account_status(&h, &renewed).await, 200);
    assert_eq!(account_status(&h, &other).await, 401);
    assert_eq!(login(&h, USER, PASSWORD, &[]).await.status, 401);
    assert_eq!(login(&h, USER, "a new long password", &[]).await.status, 200);
}

#[tokio::test]
async fn a_wrong_old_password_is_403_and_guessing_it_is_limited_with_a_retry_after() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let wrong = change(&h, &token, "not the password", "a new long password").await;
    assert_eq!(wrong.status, 403, "{}", wrong.text());
    for _ in 0..4 {
        assert_eq!(
            change(&h, &token, "not the password", "a new long password")
                .await
                .status,
            403
        );
    }
    let limited = change(&h, &token, PASSWORD, "a new long password").await;
    assert_eq!(limited.status, 429, "{}", limited.text());
    assert!(limited.headers.contains_key("retry-after"));
    // Nothing changed: after the minute the old password still works.
    h.clock.advance(Duration::from_secs(61));
    assert_eq!(login(&h, USER, PASSWORD, &[]).await.status, 200);
}

/// A request of the two-step routes as a page makes it, with a bearer token.
async fn two_step(h: &Hosted, token: &str, method: &str, path: &str, body: serde_json::Value) -> Answer {
    let origin = format!("http://127.0.0.1:{}", h.port());
    let bearer = format!("Bearer {token}");
    request(
        h.port(),
        method,
        path,
        &[("X-Azazel", "1"), ("Origin", &origin), ("Authorization", &bearer)],
        &body.to_string(),
    )
    .await
}

fn base32_decode(text: &str) -> Vec<u8> {
    let (mut bits, mut have, mut out) = (0u32, 0u32, Vec::new());
    for c in text.bytes() {
        let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
            .iter()
            .position(|a| *a == c)
            .unwrap() as u32;
        bits = (bits << 5 | v) & 0xfff;
        have += 5;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    out
}

fn code_now(h: &Hosted, secret: &[u8]) -> String {
    let secs = h
        .clock
        .now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    azazel_remote::totp_code(secret, secs / azazel_remote::TOTP_STEP_SECS)
}

#[tokio::test]
async fn two_step_sign_in_is_turned_on_with_a_code_and_recovery_codes_work_once() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let started = two_step(
        &h,
        &token,
        "POST",
        "/api/account/totp",
        serde_json::json!({ "password": PASSWORD }),
    )
    .await;
    assert_eq!(started.status, 200, "{}", started.text());
    let secret = base32_decode(started.json()["secret"].as_str().unwrap());
    assert!(
        started.json()["uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/")
    );
    // Handed out is not on.
    assert!(!h.accounts.has_totp());
    assert_eq!(login(&h, USER, PASSWORD, &[]).await.status, 200);

    let wrong = two_step(
        &h,
        &token,
        "POST",
        "/api/account/totp/confirm",
        serde_json::json!({ "code": "000000" }),
    )
    .await;
    assert_eq!(wrong.status, 400);
    let code = code_now(&h, &secret);
    let done = two_step(
        &h,
        &token,
        "POST",
        "/api/account/totp/confirm",
        serde_json::json!({ "code": code }),
    )
    .await;
    assert_eq!(done.status, 200, "{}", done.text());
    let recovery: Vec<String> = done.json()["recovery"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect();
    assert_eq!(recovery.len(), 10);
    assert!(h.accounts.has_totp());
    // The recovery codes are not on disk in the clear.
    let stored = std::fs::read_to_string(h._dir.path().join("account.json")).unwrap();
    assert!(!stored.contains(&recovery[0]));

    // The password alone no longer signs in; the code that confirmed is spent.
    let bare = login(&h, USER, PASSWORD, &[]).await;
    assert_eq!(bare.status, 401);
    assert_eq!(bare.json()["needs_totp"], true);
    h.clock.advance(Duration::from_secs(120));
    let with = |extra: serde_json::Value| {
        let h = &h;
        async move {
            let origin = format!("http://127.0.0.1:{}", h.port());
            let mut body = serde_json::json!({ "user": USER, "password": PASSWORD, "bearer": true });
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            request(
                h.port(),
                "POST",
                "/api/login",
                &[("X-Azazel", "1"), ("Origin", &origin)],
                &body.to_string(),
            )
            .await
        }
    };
    let code = code_now(&h, &secret);
    assert_eq!(with(serde_json::json!({ "totp": code })).await.status, 200);
    assert_eq!(
        with(serde_json::json!({ "totp": code })).await.status,
        401,
        "a code works once"
    );
    assert_eq!(
        with(serde_json::json!({ "recovery": recovery[0] })).await.status,
        200
    );
    assert_eq!(
        with(serde_json::json!({ "recovery": recovery[0] })).await.status,
        401
    );
    assert_eq!(
        with(serde_json::json!({ "recovery": recovery[1].to_uppercase() }))
            .await
            .status,
        200
    );

    // Turning it off needs the password.
    let refused = two_step(
        &h,
        &token,
        "DELETE",
        "/api/account/totp",
        serde_json::json!({ "password": "not the password", "code": recovery[2] }),
    )
    .await;
    assert_eq!(refused.status, 403);
    // The password alone is not enough, and neither is a wrong code.
    let bare = two_step(
        &h,
        &token,
        "DELETE",
        "/api/account/totp",
        serde_json::json!({ "password": PASSWORD }),
    )
    .await;
    assert_eq!(bare.status, 400);
    let bad = two_step(
        &h,
        &token,
        "DELETE",
        "/api/account/totp",
        serde_json::json!({ "password": PASSWORD, "code": "nope" }),
    )
    .await;
    assert_eq!(bad.status, 400);
    assert!(h.accounts.has_totp());
    let off = two_step(
        &h,
        &token,
        "DELETE",
        "/api/account/totp",
        serde_json::json!({ "password": PASSWORD, "code": recovery[2] }),
    )
    .await;
    assert_eq!(off.status, 204, "{}", off.text());
    assert!(!h.accounts.has_totp());
}

async fn start(h: &Hosted, token: &str, password: &str) -> Answer {
    two_step(
        h,
        token,
        "POST",
        "/api/account/totp",
        serde_json::json!({ "password": password }),
    )
    .await
}

async fn confirm(h: &Hosted, token: &str, code: &str) -> Answer {
    two_step(
        h,
        token,
        "POST",
        "/api/account/totp/confirm",
        serde_json::json!({ "code": code }),
    )
    .await
}

fn secret_of(a: &Answer) -> Vec<u8> {
    base32_decode(a.json()["secret"].as_str().unwrap())
}

#[tokio::test]
async fn starting_needs_the_password_and_a_later_start_replaces_the_secret() {
    let h = hosted(&["127.0.0.1"]).await;
    let token = token(&h).await;
    assert_eq!(start(&h, &token, "not the password").await.status, 403);
    // Nothing was handed out: there is nothing to confirm.
    assert_eq!(confirm(&h, &token, "123456").await.status, 400);
    let first = secret_of(&start(&h, &token, PASSWORD).await);
    let second = secret_of(&start(&h, &token, PASSWORD).await);
    assert_ne!(first, second);
    assert_eq!(confirm(&h, &token, &code_now(&h, &first)).await.status, 400);
    assert_eq!(confirm(&h, &token, &code_now(&h, &second)).await.status, 200);
    // On: starting again is refused.
    assert_eq!(start(&h, &token, PASSWORD).await.status, 409);
}

#[tokio::test]
async fn a_secret_not_confirmed_within_ten_minutes_is_refused() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let secret = secret_of(&start(&h, &token, PASSWORD).await);
    h.clock.advance(Duration::from_secs(11 * 60));
    assert_eq!(confirm(&h, &token, &code_now(&h, &secret)).await.status, 400);
    assert!(!h.accounts.has_totp());
}

#[tokio::test]
async fn turning_two_step_on_or_off_signs_the_other_sessions_out() {
    let h = hosted(&["127.0.0.1"]).await;
    let mine = login(&h, USER, PASSWORD, &[("X-Forwarded-For", "10.1.1.1")])
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let other = login(&h, USER, PASSWORD, &[("X-Forwarded-For", "10.1.1.2")])
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let secret = secret_of(&start(&h, &mine, PASSWORD).await);
    let done = confirm(&h, &mine, &code_now(&h, &secret)).await;
    assert_eq!(done.status, 200, "{}", done.text());
    let codes = done.json()["recovery"].clone();
    assert_eq!(account_status(&h, &mine).await, 200);
    assert_eq!(account_status(&h, &other).await, 401);
    let origin = format!("http://127.0.0.1:{}", h.port());
    let body =
        serde_json::json!({ "user": USER, "password": PASSWORD, "bearer": true, "recovery": codes[0] })
            .to_string();
    let third = request(
        h.port(),
        "POST",
        "/api/login",
        &[
            ("X-Azazel", "1"),
            ("Origin", &origin),
            ("X-Forwarded-For", "10.1.1.3"),
        ],
        &body,
    )
    .await;
    let third = third.json()["token"].as_str().unwrap().to_string();
    assert_eq!(account_status(&h, &third).await, 200);
    let off = two_step(
        &h,
        &mine,
        "DELETE",
        "/api/account/totp",
        serde_json::json!({ "password": PASSWORD, "code": codes[1] }),
    )
    .await;
    assert_eq!(off.status, 204, "{}", off.text());
    assert_eq!(account_status(&h, &mine).await, 200);
    assert_eq!(account_status(&h, &third).await, 401);
}

#[tokio::test]
async fn the_local_password_reset_also_turns_two_step_off() {
    let h = hosted(&[]).await;
    let token = token(&h).await;
    let secret = secret_of(&start(&h, &token, PASSWORD).await);
    assert_eq!(confirm(&h, &token, &code_now(&h, &secret)).await.status, 200);
    h.accounts.reset_password("a new long password").unwrap();
    assert!(!h.accounts.has_totp());
    assert_eq!(login(&h, USER, "a new long password", &[]).await.status, 200);
}
