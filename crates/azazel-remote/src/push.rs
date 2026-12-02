//! Web Push for the page: a ping with no body, sent when a session starts to need the person.
//!
//! The push carries no text at all (not even a session name), so nothing about a session can
//! reach a push service; the service worker shows one fixed line. A subscription is one endpoint
//! per signed-in device, kept in memory and dropped with the device. Only the VAPID key, which
//! says who may push to those endpoints, is kept on disk.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::json;

use crate::SessionInfo;
use crate::server::Shared;

const KEY_FILE: &str = "web-push-key";
/// Subscriptions one server keeps; each is a request to a third party on every ping.
const MAX_SUBSCRIPTIONS: usize = 100;
/// Whom a push service may write to about a misbehaving sender.
const SUBJECT: &str = "mailto:azazel@example.invalid";

pub(crate) struct Push {
    key: EcdsaKeyPair,
    /// The public key as the page's `applicationServerKey`: base64url of the 65-byte point.
    public: String,
    /// Device id to the endpoint of its subscription.
    subs: Mutex<HashMap<String, String>>,
}

impl Push {
    /// Loads the VAPID key from `dir`, or makes one and stores it there for the owner alone.
    pub fn open(dir: &Path) -> std::io::Result<Push> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(KEY_FILE);
        let rng = SystemRandom::new();
        let stored = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| STANDARD.decode(text.trim()).ok())
            .and_then(|der| EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng).ok());
        let key = match stored {
            Some(key) => key,
            None => {
                let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                    .map_err(|_| std::io::Error::other("cannot make a push key"))?;
                crate::account::write_atomic(&path, STANDARD.encode(der.as_ref()).as_bytes(), true)?;
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der.as_ref(), &rng)
                    .map_err(|_| std::io::Error::other("cannot use the push key"))?
            }
        };
        let public = URL_SAFE_NO_PAD.encode(key.public_key().as_ref());
        Ok(Push {
            key,
            public,
            subs: Mutex::new(HashMap::new()),
        })
    }

    pub fn public(&self) -> &str {
        &self.public
    }

    fn subs(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.subs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keeps `endpoint` as the device's one subscription. False when the server is full.
    pub fn subscribe(&self, device: &str, endpoint: &str) -> bool {
        let mut subs = self.subs();
        if !subs.contains_key(device) && subs.len() >= MAX_SUBSCRIPTIONS {
            return false;
        }
        subs.insert(device.to_string(), endpoint.to_string());
        true
    }

    pub fn unsubscribe(&self, device: &str) {
        self.subs().remove(device);
    }

    pub fn clear(&self) {
        self.subs().clear();
    }

    pub fn subscribed(&self, device: &str) -> bool {
        self.subs().contains_key(device)
    }

    pub fn count(&self) -> usize {
        self.subs().len()
    }

    /// The signed-in devices' subscriptions only.
    fn retain(&self, alive: &HashSet<String>) {
        self.subs().retain(|device, _| alive.contains(device));
    }

    fn jwt(&self, endpoint: &str) -> Option<String> {
        let host = endpoint.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
        let exp = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() + 12 * 3600;
        let head = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = URL_SAFE_NO_PAD
            .encode(json!({ "aud": format!("https://{host}"), "exp": exp, "sub": SUBJECT }).to_string());
        let input = format!("{head}.{claims}");
        let signature = self.key.sign(&SystemRandom::new(), input.as_bytes()).ok()?;
        Some(format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref())))
    }

    /// The ping to one endpoint: no body, signed with the VAPID key.
    fn request(&self, client: &reqwest::Client, endpoint: &str) -> Option<reqwest::Request> {
        client
            .post(endpoint)
            .header(
                "Authorization",
                format!("vapid t={}, k={}", self.jwt(endpoint)?, self.public),
            )
            .header("TTL", "3600")
            .header("Urgency", "high")
            .build()
            .ok()
    }

    async fn ping(&self, client: &reqwest::Client) {
        let targets: Vec<(String, String)> =
            self.subs().iter().map(|(d, e)| (d.clone(), e.clone())).collect();
        futures::future::join_all(targets.into_iter().map(|(device, endpoint)| async move {
            let Some(request) = self.request(client, &endpoint) else {
                return;
            };
            // The client's own timeout bounds a hung endpoint; the others go at the same time.
            // 403 (the key changed), 404 and 410: the subscription is of no use any more.
            if let Ok(res) = client.execute(request).await
                && matches!(res.status().as_u16(), 403 | 404 | 410)
            {
                self.unsubscribe(&device);
            }
        }))
        .await;
    }
}

/// Whether `endpoint` is the https address of a known push service. A list, not a rule about
/// addresses: the server sends a request to whatever a signed-in device names here.
pub(crate) fn valid_endpoint(endpoint: &str) -> bool {
    const HOSTS: [&str; 2] = ["fcm.googleapis.com", "web.push.apple.com"];
    const SUFFIXES: [&str; 3] = [
        ".push.services.mozilla.com",
        ".notify.windows.com",
        ".push.apple.com",
    ];
    if endpoint.len() > 2048 {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(endpoint) else {
        return false;
    };
    // The allow-list below is the check; the parser has turned forms such as 127.1 into addresses,
    // which no entry matches.
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && (HOSTS.contains(&host.as_str()) || SUFFIXES.iter().any(|s| host.ends_with(s)))
}

/// What a session asks of the person; the rule of `web/src/lib/attention.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Error,
    Waiting,
    Working,
    Idle,
}

pub(crate) fn mark(s: &SessionInfo) -> Mark {
    match s.state.as_str() {
        "interrupted" | "failed" => Mark::Error,
        "idle" if s.error.is_some() => Mark::Error,
        "waiting for you" => Mark::Waiting,
        "working" => Mark::Working,
        _ => Mark::Idle,
    }
}

/// Whether anything changed to need the person: a session now waiting or failed that was not, or
/// one that finished a run.
pub(crate) fn asks(before: &HashMap<String, Mark>, now: &HashMap<String, Mark>) -> bool {
    now.iter().any(|(id, &mark)| {
        let was = before.get(id).copied();
        match mark {
            Mark::Error | Mark::Waiting => was != Some(mark),
            Mark::Idle => matches!(was, Some(Mark::Working | Mark::Waiting)),
            Mark::Working => false,
        }
    })
}

/// Watches the sessions and pings the subscribed devices when one starts to need the person.
pub(crate) fn watch(shared: Arc<Shared>, push: Arc<Push>) {
    tokio::spawn(async move {
        #[allow(clippy::disallowed_methods)]
        let client = {
            let _ = rustls::crypto::ring::default_provider().install_default();
            // A push service never redirects; following one would let an endpoint point the
            // server at an internal address.
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .https_only(true)
                .timeout(Duration::from_secs(5))
                .build()
        };
        let Ok(client) = client else {
            return;
        };
        let mut seen: Option<HashMap<String, Mark>> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tokio::select! {
                _ = shared.cancel.cancelled() => return,
                _ = tick.tick() => {}
            }
            let alive: HashSet<String> = match shared.accounts.clone() {
                Some(accounts) => tokio::task::spawn_blocking(move || {
                    accounts.sessions().into_iter().map(|s| s.id).collect()
                })
                .await
                .unwrap_or_default(),
                None => shared.auth.devices().into_iter().map(|d| d.id).collect(),
            };
            push.retain(&alive);
            if push.count() == 0 {
                seen = None;
                continue;
            }
            let now: HashMap<String, Mark> = shared
                .sessions
                .list()
                .await
                .iter()
                .map(|s| (s.id.clone(), mark(s)))
                .collect();
            if seen.as_ref().is_some_and(|before| asks(before, &now)) {
                push.ping(&client).await;
            }
            seen = Some(now);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(list: &[(&str, Mark)]) -> HashMap<String, Mark> {
        list.iter().map(|(id, m)| (id.to_string(), *m)).collect()
    }

    #[test]
    fn a_ping_goes_for_what_needs_the_person_and_not_for_a_run_that_goes_on() {
        let working = marks(&[("a", Mark::Working)]);
        assert!(asks(&working, &marks(&[("a", Mark::Waiting)])));
        assert!(asks(&working, &marks(&[("a", Mark::Error)])));
        assert!(asks(&working, &marks(&[("a", Mark::Idle)])));
        assert!(!asks(&working, &working));
        assert!(!asks(
            &marks(&[("a", Mark::Idle)]),
            &marks(&[("a", Mark::Working)])
        ));
        assert!(!asks(
            &marks(&[("a", Mark::Waiting)]),
            &marks(&[("a", Mark::Waiting)])
        ));
        assert!(!asks(
            &marks(&[("a", Mark::Error)]),
            &marks(&[("a", Mark::Error)])
        ));
    }

    #[test]
    fn only_https_endpoints_of_named_hosts_are_pinged() {
        assert!(valid_endpoint("https://fcm.googleapis.com/fcm/send/abc"));
        assert!(valid_endpoint(
            "https://updates.push.services.mozilla.com:443/wpush/v2/x"
        ));
        for bad in [
            "http://fcm.googleapis.com/x",
            "https://127.0.0.1/x",
            "https://127.1/x",
            "https://0x7f.1/x",
            "https://2130706433/x",
            "https://push.example.com/x",
            "https://evil.com/.push.apple.com",
            "https://fcm.googleapis.com.evil.com/x",
            "https://[::1]/x",
            "https://localhost/x",
            "https://printer.local/x",
            "https://user@fcm.googleapis.com/x",
            "https://fcm.googleapis.com@evil/x",
        ] {
            assert!(!valid_endpoint(bad), "{bad}");
        }
    }

    #[test]
    fn the_key_is_kept_and_the_ping_has_no_body() {
        let dir = tempfile::tempdir().unwrap();
        let first = Push::open(dir.path()).unwrap();
        assert_eq!(Push::open(dir.path()).unwrap().public(), first.public());
        let _ = rustls::crypto::ring::default_provider().install_default();
        #[allow(clippy::disallowed_methods)]
        let client = reqwest::Client::new();
        let request = first.request(&client, "https://push.example.com/abc").unwrap();
        assert!(request.body().is_none());
        let auth = request.headers()["authorization"].to_str().unwrap().to_string();
        assert!(auth.starts_with("vapid t=") && auth.ends_with(&format!("k={}", first.public())));
    }
}
