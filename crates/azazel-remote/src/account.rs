//! The one account of `azazel serve`: its password (argon2id), the sessions it signed in
//! (kept as the SHA-256 of their token), the limits on guessing, and the list of recent sign-ins.
//!
//! Two files under the directory it is opened on, written by atomic rename and readable by the
//! owner only: `account.json` and `sessions.json`. Another process (`azazel serve password`,
//! `azazel serve sessions --revoke-all`) may change them while the server runs; [`Accounts::refresh`]
//! notices and signs out what is gone. The store has a single account, but nothing in the file
//! formats stops a second one being added.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::limits::{Clock, Window, client_key, since_epoch};
use crate::totp;

const MINUTE: Duration = Duration::from_secs(60);
/// Attempts one address may make a minute.
const PER_ADDRESS: usize = 5;
/// Failures in a row after which an address is turned away for [`LOCKOUT`]. The lock is on the
/// address, not the account: whoever guesses must not be able to lock the owner out.
const LOCK_AFTER: u32 = 10;
const LOCKOUT: Duration = Duration::from_secs(15 * 60);
/// Addresses the limits remember at once. When the table is full the one that failed longest ago
/// is forgotten, so that a flood of addresses cannot grow it without end.
const MAX_ADDRESSES: usize = 10_000;
/// Password checks (argon2 takes 19 MiB and some milliseconds each) that run at once, whoever asks.
const VERIFYING: usize = 4;
/// A session's last use, and with it its expiry, moves forward at most this often, and at least
/// twice in its lifetime.
const REFRESH_EVERY: Duration = Duration::from_secs(24 * 3600);
/// Wrong codes of the authenticator app, with the password right, after which codes are refused
/// for the account whatever the address; the refusal starts at [`CODE_DELAY`] and doubles with each
/// further wrong code, up to [`CODE_DELAY_MAX`]. The password does not protect a code from guessing
/// by someone who has it, and the addresses limits can be walked around.
const CODE_FREE: u32 = 5;
const CODE_DELAY: Duration = Duration::from_secs(30);
const CODE_DELAY_MAX: Duration = Duration::from_secs(3600);
/// Sign-ins the history keeps, and failures it keeps: each kind has its own count, so that a
/// flood of failed guesses cannot push the owner's sign-ins out of the list.
const HISTORY: usize = 50;
/// The shortest two-step secret taken (RFC 4226 asks for 128 bits).
const MIN_TOTP_SECRET: usize = 16;
pub const MIN_PASSWORD: usize = 12;
pub const MAX_PASSWORD: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountError {
    /// The user name or password is not acceptable; the text says why.
    Invalid(String),
    /// The old password given is not the password.
    Wrong,
    /// Too many attempts from this address: try again after `retry_after`.
    Limited { retry_after: Duration },
    /// The store could not be read or written.
    Failed(String),
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccountError::Invalid(why) | AccountError::Failed(why) => f.write_str(why),
            AccountError::Wrong => f.write_str("that is not the current password"),
            AccountError::Limited { retry_after } => {
                write!(
                    f,
                    "too many attempts: wait {} seconds",
                    retry_after.as_secs().max(1)
                )
            }
        }
    }
}

impl std::error::Error for AccountError {}

impl From<io::Error> for AccountError {
    fn from(e: io::Error) -> AccountError {
        AccountError::Failed(e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInError {
    /// No account exists yet: the server was started without `AZAZEL_ADMIN_USER` and a password.
    NoAccount,
    /// The user name or the password (or the code) is wrong; which one is not said.
    Wrong,
    /// The password was right and a code of the authenticator app is needed.
    NeedsTotp,
    /// Too many attempts: try again after `retry_after`.
    Limited {
        retry_after: Duration,
    },
    Failed(String),
}

/// A signed-in browser or program.
#[derive(Debug, Clone)]
pub struct SessionRecord {
    /// Names the session in lists and revocations; not a secret.
    pub id: String,
    pub created: SystemTime,
    pub last_used: SystemTime,
    pub expires: SystemTime,
    pub agent: String,
    pub address: String,
    /// Cancelled when the session is revoked or ends, which closes its sockets.
    pub cancel: CancellationToken,
    /// Set on the copy a lookup returns when that lookup moved the expiry: the browser's cookie
    /// must then be sent again with the new lifetime.
    pub renewed: bool,
}

/// One entry of the list of recent sign-ins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInRecord {
    pub at: SystemTime,
    pub ok: bool,
    pub address: String,
    pub agent: String,
    /// What went wrong, for a failure.
    pub why: String,
}

pub struct SignIn {
    /// The secret the browser keeps; only its hash is stored.
    pub token: String,
    pub session: SessionRecord,
}

#[derive(Serialize, Deserialize, Clone)]
struct AccountFile {
    user: String,
    /// A PHC string: algorithm, parameters, salt and hash.
    hash: String,
    created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    totp: Option<TotpFile>,
    /// A secret that was handed out and not yet confirmed with a code; not a sign-in factor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    totp_pending: Option<PendingTotp>,
}

#[derive(Serialize, Deserialize, Clone)]
struct PendingTotp {
    /// Base64 of the secret.
    secret: String,
    /// When it was handed out, in seconds since the epoch.
    started: u64,
}

/// How long a handed-out secret waits for its first code.
const PENDING_TTL: u64 = 10 * 60;

#[derive(Serialize, Deserialize, Clone)]
struct TotpFile {
    /// Base64 of the shared secret.
    secret: String,
    last_step: Option<u64>,
    /// SHA-256 (base64) of each recovery code not used yet.
    #[serde(default)]
    recovery: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct SessionsFile {
    #[serde(default)]
    sessions: Vec<StoredSession>,
    #[serde(default)]
    history: Vec<StoredHistory>,
}

#[derive(Serialize, Deserialize, Clone)]
struct StoredSession {
    /// SHA-256 of the token, base64.
    hash: String,
    id: String,
    created: u64,
    last_used: u64,
    expires: u64,
    agent: String,
    address: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct StoredHistory {
    at: u64,
    ok: bool,
    address: String,
    agent: String,
    why: String,
}

struct Live {
    hash: String,
    record: SessionRecord,
}

/// What the limits know of one client address.
struct Address {
    window: Window,
    in_a_row: u32,
    last_failure: SystemTime,
    locked_until: Option<SystemTime>,
}

impl Address {
    fn new(now: SystemTime) -> Address {
        Address {
            window: Window::new(MINUTE, PER_ADDRESS),
            in_a_row: 0,
            last_failure: now,
            locked_until: None,
        }
    }

    /// Whether anything about it is still worth remembering.
    fn matters(&mut self, now: SystemTime) -> bool {
        !self.window.is_idle(since_epoch(now))
            || self.locked_until.is_some_and(|until| until > now)
            || (self.in_a_row > 0 && now.duration_since(self.last_failure).unwrap_or_default() < LOCKOUT)
    }
}

struct State {
    sessions: Vec<Live>,
    history: VecDeque<SignInRecord>,
    /// Modified time and length of `sessions.json` as last read or written.
    seen: Option<(SystemTime, u64)>,
    per_address: HashMap<IpAddr, Address>,
    /// Wrong codes in a row, and until when codes are refused.
    wrong_codes: u32,
    codes_refused_until: Option<SystemTime>,
}

pub struct Accounts {
    dir: PathBuf,
    clock: Arc<dyn Clock>,
    /// How long a session lasts after its last use.
    ttl: Duration,
    state: Mutex<State>,
    /// Bounds the password checks that run at once.
    verifying: Arc<tokio::sync::Semaphore>,
}

fn secs(time: SystemTime) -> u64 {
    since_epoch(time).as_secs()
}

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

/// How many recovery codes turning two-step sign-in on hands out.
const RECOVERY_CODES: usize = 10;

fn limited(e: SignInError) -> AccountError {
    match e {
        SignInError::Limited { retry_after } => AccountError::Limited { retry_after },
        other => AccountError::Failed(format!("{other:?}")),
    }
}

/// `xxxxx-xxxxx`: ten characters of 32 (50 bits), without the ones easily mixed up.
fn new_recovery_code() -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let letters: String = rand::random::<[u8; 10]>()
        .iter()
        .map(|b| char::from(ALPHABET[usize::from(b & 31)]))
        .collect();
    format!("{}-{}", &letters[..5], &letters[5..])
}

/// What a typed recovery code is compared as: no dashes or spaces, any case.
fn clean_recovery(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn hash_token(token: &str) -> String {
    STANDARD.encode(Sha256::digest(token.as_bytes()))
}

/// Text for the list of sign-ins: no control characters, bounded.
fn tidy(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(200).collect()
}

fn hasher() -> Result<Argon2<'static>, AccountError> {
    // 19 MiB, two passes, one lane: the minimum OWASP recommends for argon2id.
    let params = Params::new(19 * 1024, 2, 1, None).map_err(|e| AccountError::Failed(e.to_string()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn hash_password(password: &str) -> Result<String, AccountError> {
    let salt = rand::random::<[u8; 16]>();
    hasher()?
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|e| AccountError::Failed(e.to_string()))
}

/// Whether `password` is the one `hash` (a PHC string) was made from. A hash that cannot be read
/// matches nothing.
fn verify_hash(password: &str, hash: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), hash)
        .is_ok()
}

fn check_user(user: &str) -> Result<String, AccountError> {
    let user = user.trim();
    if user.is_empty() || user.chars().count() > 64 || user.chars().any(char::is_control) {
        return Err(AccountError::Invalid(
            "the user name is 1 to 64 characters, with no control characters".into(),
        ));
    }
    Ok(user.to_string())
}

fn check_password(password: &str) -> Result<(), AccountError> {
    let length = password.chars().count();
    if !(MIN_PASSWORD..=MAX_PASSWORD).contains(&length) {
        return Err(AccountError::Invalid(format!(
            "the password is {MIN_PASSWORD} to {MAX_PASSWORD} characters long"
        )));
    }
    Ok(())
}

/// Writes `bytes` to `path` through a file beside it that is renamed over it, so that a reader
/// sees the old content or the new and never half of it. The file is the owner's alone. `durable`
/// waits for the disk before the rename; a write that can be redone leaves that out.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
    let temp = path.with_extension(format!("tmp{:x}", rand::random::<u32>()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        if durable {
            file.sync_all()?;
        }
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

impl Accounts {
    /// Opens the store in `dir`, which is made when missing. A session lasts `session_ttl` after its
    /// last use.
    pub fn open(dir: &Path, clock: Arc<dyn Clock>, session_ttl: Duration) -> io::Result<Accounts> {
        std::fs::create_dir_all(dir)?;
        let accounts = Accounts {
            dir: dir.to_path_buf(),
            clock,
            ttl: session_ttl,
            state: Mutex::new(State {
                sessions: Vec::new(),
                history: VecDeque::new(),
                seen: None,
                per_address: HashMap::new(),
                wrong_codes: 0,
                codes_refused_until: None,
            }),
            verifying: Arc::new(tokio::sync::Semaphore::new(VERIFYING)),
        };
        {
            let mut state = accounts.lock();
            accounts.sync(&mut state)?;
        }
        Ok(accounts)
    }

    /// Runs `work`, which reads or writes the files of the store and may wait for their lock, on a
    /// blocking thread, so that a handler does not hold up the runtime.
    async fn blocking<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Accounts) -> T + Send + 'static,
    ) -> T {
        let this = self.clone();
        match tokio::task::spawn_blocking(move || work(&this)).await {
            Ok(done) => done,
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }

    /// [`Accounts::fail`] on a blocking thread.
    async fn failing(self: &Arc<Self>, from: IpAddr, agent: &str, why: &'static str) -> SignInError {
        let agent = agent.to_string();
        self.blocking(move |accounts| accounts.fail(from, &agent, why))
            .await
    }

    /// Hashes a new password on a blocking thread, one of the few at a time that argon2 may take.
    async fn hash(self: &Arc<Self>, password: &str) -> Result<String, AccountError> {
        let Ok(permit) = self.verifying.clone().acquire_owned().await else {
            return Err(AccountError::Failed("the server is stopping".into()));
        };
        let password = password.to_string();
        let hash = self.blocking(move |_| hash_password(&password)).await;
        drop(permit);
        hash
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Holds the store against other processes (`azazel serve password`, a second server) until
    /// the returned file is dropped. Every read-modify-write of the two files takes it, after the
    /// mutex, and never twice at once: the lock does not nest.
    fn file_lock(&self) -> io::Result<std::fs::File> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn account_path(&self) -> PathBuf {
        self.dir.join("account.json")
    }

    fn sessions_path(&self) -> PathBuf {
        self.dir.join("sessions.json")
    }

    fn load_account(&self) -> io::Result<Option<AccountFile>> {
        match std::fs::read(self.account_path()) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("account.json: {e}"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn save_account(&self, account: &AccountFile) -> io::Result<()> {
        write_atomic(&self.account_path(), &serde_json::to_vec_pretty(account)?, true)
    }

    fn fingerprint(&self) -> Option<(SystemTime, u64)> {
        let meta = std::fs::metadata(self.sessions_path()).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    /// Reads `sessions.json` again when another process changed it: sessions that are gone from it
    /// are cancelled, new ones are taken up.
    fn sync(&self, state: &mut State) -> io::Result<()> {
        let now = self.clock.now();
        let current = self.fingerprint();
        if current != state.seen || state.seen.is_none() {
            let file: SessionsFile = match std::fs::read(self.sessions_path()) {
                Ok(bytes) => serde_json::from_slice(&bytes)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("sessions.json: {e}")))?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => SessionsFile::default(),
                Err(e) => return Err(e),
            };
            let mut kept = Vec::new();
            for stored in file.sessions {
                match state.sessions.iter().position(|live| live.hash == stored.hash) {
                    Some(n) => kept.push(state.sessions.swap_remove(n)),
                    None => kept.push(Live {
                        hash: stored.hash,
                        record: SessionRecord {
                            id: stored.id,
                            created: at(stored.created),
                            last_used: at(stored.last_used),
                            expires: at(stored.expires),
                            agent: stored.agent,
                            address: stored.address,
                            cancel: CancellationToken::new(),
                            renewed: false,
                        },
                    }),
                }
            }
            for gone in state.sessions.drain(..) {
                gone.record.cancel.cancel();
            }
            state.sessions = kept;
            state.history = file
                .history
                .into_iter()
                .map(|h| SignInRecord {
                    at: at(h.at),
                    ok: h.ok,
                    address: h.address,
                    agent: h.agent,
                    why: h.why,
                })
                .collect();
            state.seen = current;
        }
        state.sessions.retain(|live| {
            let alive = live.record.expires > now;
            if !alive {
                live.record.cancel.cancel();
            }
            alive
        });
        Ok(())
    }

    fn persist(&self, state: &mut State) -> io::Result<()> {
        self.persist_with(state, true)
    }

    /// Writes `sessions.json`. `durable` is false for the note of a failed sign-in, which is only
    /// history: an attacker's guesses must not cost an fsync each.
    fn persist_with(&self, state: &mut State, durable: bool) -> io::Result<()> {
        let file = SessionsFile {
            sessions: state
                .sessions
                .iter()
                .map(|live| StoredSession {
                    hash: live.hash.clone(),
                    id: live.record.id.clone(),
                    created: secs(live.record.created),
                    last_used: secs(live.record.last_used),
                    expires: secs(live.record.expires),
                    agent: live.record.agent.clone(),
                    address: live.record.address.clone(),
                })
                .collect(),
            history: state
                .history
                .iter()
                .map(|h| StoredHistory {
                    at: secs(h.at),
                    ok: h.ok,
                    address: h.address.clone(),
                    agent: h.agent.clone(),
                    why: h.why.clone(),
                })
                .collect(),
        };
        write_atomic(&self.sessions_path(), &serde_json::to_vec_pretty(&file)?, durable)?;
        state.seen = self.fingerprint();
        Ok(())
    }

    fn note(&self, state: &mut State, ok: bool, from: IpAddr, agent: &str, why: &str) {
        state.history.push_back(SignInRecord {
            at: self.clock.now(),
            ok,
            address: from.to_string(),
            agent: tidy(agent),
            why: why.to_string(),
        });
        if state.history.iter().filter(|h| h.ok == ok).count() > HISTORY
            && let Some(n) = state.history.iter().position(|h| h.ok == ok)
        {
            state.history.remove(n);
        }
    }

    /// Whether an account exists.
    pub fn exists(&self) -> bool {
        matches!(self.load_account(), Ok(Some(_)))
    }

    /// The user name of the account.
    pub fn user(&self) -> Option<String> {
        self.load_account().ok().flatten().map(|account| account.user)
    }

    pub fn has_totp(&self) -> bool {
        matches!(self.load_account(), Ok(Some(AccountFile { totp: Some(_), .. })))
    }

    /// Makes the account from `user` and `password` when there is none; says whether it did. An
    /// account that exists is never changed by this.
    pub fn seed(&self, user: &str, password: &str) -> Result<bool, AccountError> {
        if self.load_account()?.is_some() {
            return Ok(false);
        }
        let user = check_user(user)?;
        check_password(password)?;
        let account = AccountFile {
            user,
            hash: hash_password(password)?,
            created: secs(self.clock.now()),
            totp: None,
            totp_pending: None,
        };
        // Two servers started at once make one account: the second sees the first's.
        let _file = self.file_lock()?;
        if self.load_account()?.is_some() {
            return Ok(false);
        }
        self.save_account(&account)?;
        Ok(true)
    }

    /// Turns two-step sign-in on with `secret`, or off with `None`.
    pub fn set_totp(&self, secret: Option<&[u8]>) -> Result<(), AccountError> {
        if secret.is_some_and(|secret| secret.len() < MIN_TOTP_SECRET) {
            return Err(AccountError::Invalid(format!(
                "the two-step secret needs at least {MIN_TOTP_SECRET} bytes"
            )));
        }
        let _state = self.lock();
        let _file = self.file_lock()?;
        let mut account = self
            .load_account()?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        account.totp = secret.map(|secret| TotpFile {
            secret: STANDARD.encode(secret),
            last_step: None,
            recovery: Vec::new(),
        });
        account.totp_pending = None;
        Ok(self.save_account(&account)?)
    }

    /// Hands out a new secret for two-step sign-in when `password` is the password; guessing it
    /// counts like a sign-in's. The secret counts only once [`Accounts::totp_confirm`] has seen a
    /// code of it, within ten minutes; a second start replaces the first.
    pub async fn totp_start(
        self: &Arc<Self>,
        from: IpAddr,
        agent: &str,
        password: &str,
    ) -> Result<Vec<u8>, AccountError> {
        let account = self
            .blocking(|accounts| accounts.load_account())
            .await?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        self.admit(from).map_err(limited)?;
        if !self.verify(password, &account.hash).await {
            self.failing(from, agent, "wrong password starting two-step sign-in")
                .await;
            return Err(AccountError::Wrong);
        }
        Self::succeeded(&mut self.lock(), from);
        self.blocking(move |accounts| accounts.start_totp(&account.hash))
            .await
    }

    fn start_totp(&self, verified: &str) -> Result<Vec<u8>, AccountError> {
        let _state = self.lock();
        let _file = self.file_lock()?;
        let mut account = self
            .load_account()?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        if account.hash != verified {
            return Err(AccountError::Wrong);
        }
        if account.totp.is_some() {
            return Err(AccountError::Invalid("two-step sign-in is already on".into()));
        }
        let secret = rand::random::<[u8; 20]>();
        account.totp_pending = Some(PendingTotp {
            secret: STANDARD.encode(secret),
            started: secs(self.clock.now()),
        });
        self.save_account(&account)?;
        Ok(secret.to_vec())
    }

    /// Turns two-step sign-in on when `code` is right for the secret [`Accounts::totp_start`] gave,
    /// and returns the recovery codes, which are stored hashed and never shown again. A wrong code
    /// counts against `from` like a wrong password.
    pub async fn totp_confirm(
        self: &Arc<Self>,
        from: IpAddr,
        agent: &str,
        code: &str,
        keep: &str,
    ) -> Result<Vec<String>, AccountError> {
        self.admit(from).map_err(limited)?;
        let (code, agent, keep) = (code.to_string(), agent.to_string(), keep.to_string());
        self.blocking(move |accounts| accounts.confirm_totp(&code, from, &agent, &keep))
            .await
    }

    fn confirm_totp(
        &self,
        code: &str,
        from: IpAddr,
        agent: &str,
        keep: &str,
    ) -> Result<Vec<String>, AccountError> {
        let mut state = self.lock();
        let file = self.file_lock()?;
        let mut account = self
            .load_account()?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        let pending = account
            .totp_pending
            .clone()
            .filter(|_| account.totp.is_none())
            .filter(|p| secs(self.clock.now()).saturating_sub(p.started) <= PENDING_TTL)
            .ok_or_else(|| {
                AccountError::Invalid("start again: there is no secret waiting for a code".into())
            })?;
        let secret = STANDARD.decode(&pending.secret).unwrap_or_default();
        // The step of the confirming code is spent: it cannot also be the code of the next sign-in.
        let step = (secret.len() >= MIN_TOTP_SECRET)
            .then(|| totp::verify(&secret, code, self.clock.now(), None))
            .flatten();
        let Some(step) = step else {
            drop(file);
            drop(state);
            self.fail(from, agent, "wrong code turning two-step sign-in on");
            return Err(AccountError::Invalid("that code is wrong".into()));
        };
        let codes: Vec<String> = (0..RECOVERY_CODES).map(|_| new_recovery_code()).collect();
        account.totp = Some(TotpFile {
            secret: pending.secret,
            last_step: Some(step),
            recovery: codes.iter().map(|c| hash_token(&clean_recovery(c))).collect(),
        });
        account.totp_pending = None;
        self.save_account(&account)?;
        Self::succeeded(&mut state, from);
        // Every other session signed in without the second step.
        self.sync(&mut state)?;
        self.drop_sessions(&mut state, Some(keep))?;
        Ok(codes)
    }

    /// Turns two-step sign-in off when `password` is the password and `code` is a current code or an
    /// unused recovery code; both are guessed at like a sign-in's. Every other session is signed out.
    pub async fn totp_stop(
        self: &Arc<Self>,
        from: IpAddr,
        agent: &str,
        password: &str,
        code: &str,
        keep: &str,
    ) -> Result<(), AccountError> {
        let account = self
            .blocking(|accounts| accounts.load_account())
            .await?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        self.admit(from).map_err(limited)?;
        if !self.verify(password, &account.hash).await {
            self.failing(from, agent, "wrong password turning two-step sign-in off")
                .await;
            return Err(AccountError::Wrong);
        }
        if account.totp.is_some() {
            if code.trim().is_empty() {
                self.forget_attempt(from);
                return Err(AccountError::Invalid(
                    "enter a code of your app or a recovery code".into(),
                ));
            }
            self.accept_code(code.trim(), from, agent)
                .await
                .map_err(|e| match e {
                    SignInError::Limited { retry_after } => AccountError::Limited { retry_after },
                    SignInError::Wrong => AccountError::Invalid("that code is wrong or has expired".into()),
                    other => AccountError::Failed(format!("{other:?}")),
                })?;
        }
        Self::succeeded(&mut self.lock(), from);
        let (verified, keep) = (account.hash, keep.to_string());
        self.blocking(move |accounts| accounts.stop_totp(&verified, &keep))
            .await
    }

    fn stop_totp(&self, verified: &str, keep: &str) -> Result<(), AccountError> {
        let mut state = self.lock();
        let _file = self.file_lock()?;
        let mut account = self
            .load_account()?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        // The password was checked a moment ago; a change since then must not be overridden.
        if account.hash != verified {
            return Err(AccountError::Wrong);
        }
        account.totp = None;
        account.totp_pending = None;
        self.save_account(&account)?;
        self.sync(&mut state)?;
        Ok(self.drop_sessions(&mut state, Some(keep))?)
    }

    pub async fn sign_in(
        self: &Arc<Self>,
        user: &str,
        password: &str,
        code: Option<&str>,
        from: IpAddr,
        agent: &str,
    ) -> Result<SignIn, SignInError> {
        let failed = |e: io::Error| SignInError::Failed(e.to_string());
        // Counted before anything is read, so that a limited address costs the store nothing.
        self.admit(from)?;
        let account = self
            .blocking(|accounts| accounts.load_account())
            .await
            .map_err(failed)?
            .ok_or(SignInError::NoAccount)?;
        let now = self.clock.now();
        let password_ok = self.verify(password, &account.hash).await;
        if !(password_ok && account.user == user.trim()) {
            return Err(self.failing(from, agent, "wrong user name or password").await);
        }
        if account.totp.is_some() {
            let Some(code) = code.map(str::trim).filter(|code| !code.is_empty()) else {
                // The password was right: this step is not a guess, and the next one is counted.
                self.forget_attempt(from);
                return Err(SignInError::NeedsTotp);
            };
            self.accept_code(code, from, agent).await?;
        }
        let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let hash = hash_token(&token);
        let record = SessionRecord {
            id: hash
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(16)
                .collect(),
            created: now,
            last_used: now,
            expires: now + self.ttl,
            agent: tidy(agent),
            address: from.to_string(),
            cancel: CancellationToken::new(),
            renewed: false,
        };
        let (stored, agent, verified) = (record.clone(), agent.to_string(), account.hash.clone());
        self.blocking(move |accounts| accounts.push_session(&verified, hash, stored, from, &agent))
            .await?;
        Ok(SignIn {
            token,
            session: record,
        })
    }

    /// The last step of a sign-in: keeps the session, unless the password changed since `verified`
    /// (the hash the password was checked against) was read. The password change signs every
    /// session out under the same lock, so a sign-in that was checked against the old password
    /// must not outlive it.
    fn push_session(
        &self,
        verified: &str,
        hash: String,
        record: SessionRecord,
        from: IpAddr,
        agent: &str,
    ) -> Result<(), SignInError> {
        let failed = |e: io::Error| SignInError::Failed(e.to_string());
        let mut state = self.lock();
        let file = self.file_lock().map_err(failed)?;
        let current = self.load_account().map_err(failed)?;
        if current.is_none_or(|account| account.hash != verified) {
            drop(file);
            drop(state);
            return Err(self.fail(from, agent, "the password changed during the sign-in"));
        }
        self.sync(&mut state).map_err(failed)?;
        Self::succeeded(&mut state, from);
        state.sessions.push(Live { hash, record });
        self.note(&mut state, true, from, agent, "");
        self.persist(&mut state).map_err(failed)
    }

    /// Counts an attempt from `from` before it is judged, so that attempts made at once are counted
    /// too, or says how long the address must wait.
    fn admit(&self, from: IpAddr) -> Result<(), SignInError> {
        let from = client_key(from);
        let now = self.clock.now();
        let moment = since_epoch(now);
        let mut state = self.lock();
        Self::make_room(&mut state, from, now);
        let address = state.per_address.entry(from).or_insert_with(|| Address::new(now));
        if let Some(until) = address.locked_until {
            match until.duration_since(now) {
                Ok(retry_after) if !retry_after.is_zero() => {
                    return Err(SignInError::Limited { retry_after });
                }
                _ => address.locked_until = None,
            }
        }
        if !address.window.open(moment) {
            return Err(SignInError::Limited {
                retry_after: address.window.wait(moment),
            });
        }
        address.window.record(moment);
        Ok(())
    }

    /// Keeps the table of addresses under [`MAX_ADDRESSES`] when `from` is about to join it.
    fn make_room(state: &mut State, from: IpAddr, now: SystemTime) {
        if state.per_address.len() < MAX_ADDRESSES || state.per_address.contains_key(&from) {
            return;
        }
        state.per_address.retain(|_, address| address.matters(now));
        // An address that is locked out is what the table is for: the ones that only made
        // attempts go first, so that a flood of addresses cannot wash a lockout away.
        if state.per_address.len() >= MAX_ADDRESSES
            && let Some(oldest) = state
                .per_address
                .iter()
                .min_by_key(|(_, address)| {
                    (
                        address.locked_until.is_some_and(|until| until > now),
                        address.last_failure,
                    )
                })
                .map(|(key, _)| *key)
        {
            state.per_address.remove(&oldest);
        }
    }

    /// Checks a password on a blocking thread, a few at a time.
    async fn verify(self: &Arc<Self>, password: &str, hash: &str) -> bool {
        let Ok(permit) = self.verifying.clone().acquire_owned().await else {
            return false;
        };
        let (typed, hash) = (password.to_string(), hash.to_string());
        let right = self.blocking(move |_| verify_hash(&typed, &hash)).await;
        drop(permit);
        right
    }

    /// A sign-in from `from` that worked takes its count back and ends its run of failures.
    fn succeeded(state: &mut State, from: IpAddr) {
        if let Some(address) = state.per_address.get_mut(&client_key(from)) {
            address.window.forget_last();
            address.in_a_row = 0;
        }
    }

    fn forget_attempt(&self, from: IpAddr) {
        if let Some(address) = self.lock().per_address.get_mut(&client_key(from)) {
            address.window.forget_last();
        }
    }

    /// Checks the code of the authenticator app against the account as it is on disk now, and
    /// notes the step it was for so that it works once. The check and the note are one step, so
    /// that the same code sent twice at once is taken once.
    async fn accept_code(self: &Arc<Self>, code: &str, from: IpAddr, agent: &str) -> Result<(), SignInError> {
        let (code, agent) = (code.to_string(), agent.to_string());
        self.blocking(move |accounts| accounts.check_code(&code, from, &agent))
            .await
    }

    fn check_code(&self, code: &str, from: IpAddr, agent: &str) -> Result<(), SignInError> {
        let mut state = self.lock();
        let now = self.clock.now();
        if let Some(until) = state.codes_refused_until
            && let Ok(retry_after) = until.duration_since(now)
            && !retry_after.is_zero()
        {
            return Err(SignInError::Limited { retry_after });
        }
        let failed = |e: io::Error| SignInError::Failed(e.to_string());
        let file = self.file_lock().map_err(failed)?;
        let mut account = self
            .load_account()
            .map_err(failed)?
            .ok_or(SignInError::NoAccount)?;
        let Some(totp) = account.totp.as_mut() else {
            return Ok(());
        };
        // A secret that cannot be read must not turn into a code anyone can compute.
        let secret = match STANDARD.decode(&totp.secret) {
            Ok(secret) if !secret.is_empty() => secret,
            _ => {
                drop(file);
                drop(state);
                return Err(self.fail(from, agent, "the two-step secret is unreadable"));
            }
        };
        let accepted = match totp::verify(&secret, code, self.clock.now(), totp.last_step) {
            Some(step) => {
                totp.last_step = Some(step);
                true
            }
            None => {
                // A recovery code may be typed here too. Every stored hash is compared, so that the
                // time taken does not tell where a match was.
                let typed = hash_token(&clean_recovery(code));
                let mut hit = None;
                for (n, stored) in totp.recovery.iter().enumerate() {
                    if totp::same(stored.as_bytes(), typed.as_bytes()) {
                        hit = Some(n);
                    }
                }
                hit.map(|n| totp.recovery.remove(n)).is_some()
            }
        };
        match accepted.then_some(()) {
            Some(()) => {
                self.save_account(&account).map_err(failed)?;
                state.wrong_codes = 0;
                state.codes_refused_until = None;
                Ok(())
            }
            None => {
                state.wrong_codes += 1;
                if state.wrong_codes >= CODE_FREE {
                    let doublings = (state.wrong_codes - CODE_FREE).min(7);
                    state.codes_refused_until =
                        Some(now + (CODE_DELAY * 2u32.pow(doublings)).min(CODE_DELAY_MAX));
                }
                drop(file);
                drop(state);
                Err(self.fail(from, agent, "wrong code"))
            }
        }
    }

    fn fail(&self, from: IpAddr, agent: &str, why: &str) -> SignInError {
        let mut state = self.lock();
        let now = self.clock.now();
        Self::make_room(&mut state, client_key(from), now);
        let address = state
            .per_address
            .entry(client_key(from))
            .or_insert_with(|| Address::new(now));
        address.in_a_row += 1;
        address.last_failure = now;
        if address.in_a_row >= LOCK_AFTER {
            address.locked_until = Some(now + LOCKOUT);
            address.in_a_row = 0;
        }
        match self.file_lock() {
            Ok(_file) if self.sync(&mut state).is_ok() => {
                self.note(&mut state, false, from, agent, why);
                if let Err(e) = self.persist_with(&mut state, false) {
                    tracing::warn!("cannot write the list of sign-ins: {e}");
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("cannot lock the store to note a failed sign-in: {e}"),
        }
        SignInError::Wrong
    }

    /// The session a token belongs to, while it is signed in. A session in use moves its expiry
    /// forward, at most once a day.
    pub fn session(&self, token: &str) -> Option<SessionRecord> {
        let now = self.clock.now();
        let hash = hash_token(token);
        let mut state = self.lock();
        self.sync(&mut state).ok()?;
        if !state.sessions.iter().any(|live| live.hash == hash) {
            return None;
        }
        // Only a use that moves the expiry writes, and only that one takes the lock.
        let due = state.sessions.iter().any(|live| {
            live.hash == hash
                && now.duration_since(live.record.last_used).unwrap_or_default()
                    >= REFRESH_EVERY.min(self.ttl / 2)
        });
        let _file = if due {
            let file = self.file_lock().ok()?;
            self.sync(&mut state).ok()?;
            Some(file)
        } else {
            None
        };
        let live = state.sessions.iter_mut().find(|live| live.hash == hash)?;
        let mut moved = false;
        if now.duration_since(live.record.last_used).unwrap_or_default() >= REFRESH_EVERY.min(self.ttl / 2) {
            live.record.last_used = now;
            live.record.expires = now + self.ttl;
            moved = true;
        }
        let mut record = live.record.clone();
        record.renewed = moved;
        if moved && let Err(e) = self.persist(&mut state) {
            tracing::warn!("cannot write the sessions: {e}");
        }
        Some(record)
    }

    /// When the session `id` expires now, which is later than when it was opened if it was used
    /// since; `None` when it is gone.
    pub fn expiry_of(&self, id: &str) -> Option<SystemTime> {
        let mut state = self.lock();
        self.sync(&mut state).ok()?;
        state
            .sessions
            .iter()
            .find(|live| live.record.id == id)
            .map(|live| live.record.expires)
    }

    /// Every session that is signed in, the oldest first.
    pub fn sessions(&self) -> Vec<SessionRecord> {
        let mut state = self.lock();
        let _ = self.sync(&mut state);
        let mut sessions: Vec<SessionRecord> =
            state.sessions.iter().map(|live| live.record.clone()).collect();
        sessions.sort_by_key(|record| record.created);
        sessions
    }

    /// The last sign-ins, successful or not, the latest first.
    pub fn history(&self) -> Vec<SignInRecord> {
        let mut state = self.lock();
        let _ = self.sync(&mut state);
        state.history.iter().rev().cloned().collect()
    }

    /// Signs the session `id` out, closing its sockets; says whether there was one.
    pub fn revoke(&self, id: &str) -> io::Result<bool> {
        let mut state = self.lock();
        let _file = self.file_lock()?;
        self.sync(&mut state)?;
        let Some(n) = state.sessions.iter().position(|live| live.record.id == id) else {
            return Ok(false);
        };
        state.sessions.remove(n).record.cancel.cancel();
        self.persist(&mut state)?;
        Ok(true)
    }

    /// Signs every session out except `keep`.
    pub fn revoke_except(&self, keep: Option<&str>) -> io::Result<()> {
        let mut state = self.lock();
        let _file = self.file_lock()?;
        self.sync(&mut state)?;
        self.drop_sessions(&mut state, keep)
    }

    /// The part of [`Accounts::revoke_except`] that runs with the mutex and the file lock held.
    fn drop_sessions(&self, state: &mut State, keep: Option<&str>) -> io::Result<()> {
        state.sessions.retain(|live| {
            let kept = Some(live.record.id.as_str()) == keep;
            if !kept {
                live.record.cancel.cancel();
            }
            kept
        });
        self.persist(state)
    }

    pub fn revoke_all(&self) -> io::Result<()> {
        self.revoke_except(None)
    }

    /// Notices what another process changed in the store, and ends sessions that expired. The
    /// server calls it every few seconds, so that a revocation made by `azazel serve sessions
    /// --revoke-all` closes the sockets that are open.
    pub fn refresh(&self) {
        let now = self.clock.now();
        let mut state = self.lock();
        state.per_address.retain(|_, address| address.matters(now));
        let _ = self.sync(&mut state);
    }

    /// Sets a new password when `old` is the current one, signs out every session, the caller's
    /// too, and signs the caller in again with a new token (the old one may have leaked, which is
    /// a reason to change a password). The old password is guessed at like the password of a
    /// sign-in: it counts against the limits of `from`.
    pub async fn set_password(
        self: &Arc<Self>,
        from: IpAddr,
        agent: &str,
        old: &str,
        new: &str,
    ) -> Result<SignIn, AccountError> {
        check_password(new)?;
        let account = self
            .blocking(|accounts| accounts.load_account())
            .await?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        self.admit(from).map_err(|e| match e {
            SignInError::Limited { retry_after } => AccountError::Limited { retry_after },
            other => AccountError::Failed(format!("{other:?}")),
        })?;
        if !self.verify(old, &account.hash).await {
            self.failing(from, agent, "wrong current password").await;
            return Err(AccountError::Wrong);
        }
        Self::succeeded(&mut self.lock(), from);
        let hash = self.hash(new).await?;
        let (token, stored) = self.new_session(from, agent);
        let record = stored.record.clone();
        self.blocking(move |accounts| accounts.store_password(hash, Some(stored), false))
            .await?;
        Ok(SignIn {
            token,
            session: record,
        })
    }

    /// A token for a session that starts now, and the session as the store keeps it.
    fn new_session(&self, from: IpAddr, agent: &str) -> (String, Live) {
        let now = self.clock.now();
        let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let hash = hash_token(&token);
        let record = SessionRecord {
            id: hash
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(16)
                .collect(),
            created: now,
            last_used: now,
            expires: now + self.ttl,
            agent: tidy(agent),
            address: from.to_string(),
            cancel: CancellationToken::new(),
            renewed: false,
        };
        (token, Live { hash, record })
    }

    /// Sets a new password with no questions, and signs every session out. For the person who
    /// runs `azazel serve password` on the machine.
    pub fn reset_password(&self, new: &str) -> Result<(), AccountError> {
        check_password(new)?;
        self.store_password(hash_password(new)?, None, true)
    }

    /// Keeps `hash` as the password, signs every session out and then keeps `session`, if any, in
    /// one hold of the lock: a sign-in cannot add a session between the steps (see
    /// [`Accounts::push_session`]).
    fn store_password(
        &self,
        hash: String,
        session: Option<Live>,
        clear_totp: bool,
    ) -> Result<(), AccountError> {
        let mut state = self.lock();
        let _file = self.file_lock()?;
        let mut account = self
            .load_account()?
            .ok_or_else(|| AccountError::Failed("there is no account yet".into()))?;
        account.hash = hash;
        if clear_totp {
            account.totp = None;
            account.totp_pending = None;
        }
        self.save_account(&account)?;
        self.sync(&mut state)?;
        // `drop_sessions` ends every session but the new one and writes the file.
        let keep = session.as_ref().map(|live| live.record.id.clone());
        state.sessions.extend(session);
        Ok(self.drop_sessions(&mut state, keep.as_deref())?)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;
    use crate::testing::FakeClock;

    const ME: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const PASSWORD: &str = "correct horse battery";

    fn store() -> (Arc<Accounts>, Arc<FakeClock>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(FakeClock::default());
        let accounts =
            Arc::new(Accounts::open(dir.path(), clock.clone(), Duration::from_secs(30 * 24 * 3600)).unwrap());
        assert!(accounts.seed("owner", PASSWORD).unwrap());
        (accounts, clock, dir)
    }

    async fn sign_in(
        accounts: &Arc<Accounts>,
        user: &str,
        password: &str,
        from: IpAddr,
    ) -> Result<SignIn, SignInError> {
        accounts.sign_in(user, password, None, from, "test").await
    }

    #[test]
    fn the_account_is_made_once_and_the_password_is_not_kept() {
        let (accounts, _, dir) = store();
        assert!(!accounts.seed("someone else", "another long password").unwrap());
        assert_eq!(accounts.user().as_deref(), Some("owner"));
        let kept = std::fs::read_to_string(dir.path().join("account.json")).unwrap();
        assert!(kept.contains("$argon2id$"), "{kept}");
        assert!(!kept.contains(PASSWORD));
        // A short password makes no account.
        let other = tempfile::tempdir().unwrap();
        let empty = Accounts::open(
            other.path(),
            Arc::new(FakeClock::default()),
            Duration::from_secs(60),
        )
        .unwrap();
        assert!(matches!(empty.seed("me", "short"), Err(AccountError::Invalid(_))));
        assert!(!empty.exists());
    }

    #[tokio::test]
    async fn a_wrong_user_and_a_wrong_password_are_the_same_answer() {
        let (accounts, _, _dir) = store();
        let wrong_user = sign_in(&accounts, "nobody", PASSWORD, ME).await.err().unwrap();
        let wrong_password = sign_in(&accounts, "owner", "not the password", ME)
            .await
            .err()
            .unwrap();
        assert_eq!(wrong_user, SignInError::Wrong);
        assert_eq!(wrong_password, SignInError::Wrong);
    }

    #[tokio::test]
    async fn no_account_is_said_so() {
        let dir = tempfile::tempdir().unwrap();
        let accounts = Arc::new(
            Accounts::open(
                dir.path(),
                Arc::new(FakeClock::default()),
                Duration::from_secs(60),
            )
            .unwrap(),
        );
        assert_eq!(
            sign_in(&accounts, "a", "b", ME).await.err().unwrap(),
            SignInError::NoAccount
        );
    }

    #[tokio::test]
    async fn a_session_is_kept_by_the_hash_of_its_token_and_a_revoked_one_fails() {
        let (accounts, _, dir) = store();
        let signed = sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        let kept = std::fs::read_to_string(dir.path().join("sessions.json")).unwrap();
        assert!(!kept.contains(&signed.token), "the token itself is on disk");
        assert!(accounts.session(&signed.token).is_some());
        assert!(accounts.session("not a token").is_none());
        assert!(accounts.revoke(&signed.session.id).unwrap());
        assert!(accounts.session(&signed.token).is_none());
        assert!(signed.session.cancel.is_cancelled());
        assert!(!accounts.revoke(&signed.session.id).unwrap());
    }

    #[tokio::test]
    async fn a_session_expires_after_its_lifetime_and_use_moves_it_forward_once_a_day() {
        let (accounts, clock, _dir) = store();
        let day = Duration::from_secs(24 * 3600);
        let signed = sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        clock.advance(day * 29);
        // Used on day 29: lasts until day 59.
        assert!(accounts.session(&signed.token).is_some());
        clock.advance(day * 29);
        assert!(accounts.session(&signed.token).is_some());
        // Not used for the whole lifetime: gone, and its sockets told.
        let record = accounts.session(&signed.token).unwrap();
        clock.advance(day * 31);
        assert!(accounts.session(&signed.token).is_none());
        assert!(record.cancel.is_cancelled());
    }

    #[tokio::test]
    async fn a_short_session_is_renewed_at_half_its_life_and_says_so_once() {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(FakeClock::default());
        let accounts =
            Arc::new(Accounts::open(dir.path(), clock.clone(), Duration::from_secs(3600)).unwrap());
        accounts.seed("owner", PASSWORD).unwrap();
        let signed = sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        let first = signed.session.expires;
        clock.advance(Duration::from_secs(29 * 60));
        assert!(!accounts.session(&signed.token).unwrap().renewed);
        clock.advance(Duration::from_secs(60));
        let renewed = accounts.session(&signed.token).unwrap();
        assert!(renewed.renewed && renewed.expires > first);
        assert!(!accounts.session(&signed.token).unwrap().renewed);
        // What an open socket asks when its first expiry comes.
        assert_eq!(accounts.expiry_of(&signed.session.id), Some(renewed.expires));
        assert_eq!(accounts.expiry_of("nobody"), None);
    }

    #[tokio::test]
    async fn five_failures_a_minute_stop_an_address_even_with_the_right_password() {
        let (accounts, clock, _dir) = store();
        for _ in 0..5 {
            assert_eq!(
                sign_in(&accounts, "owner", "wrong password!", ME)
                    .await
                    .err()
                    .unwrap(),
                SignInError::Wrong
            );
        }
        let limited = sign_in(&accounts, "owner", PASSWORD, ME).await.err().unwrap();
        assert!(matches!(limited, SignInError::Limited { retry_after } if retry_after > Duration::ZERO));
        let elsewhere = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
        assert!(sign_in(&accounts, "owner", PASSWORD, elsewhere).await.is_ok());
        clock.advance(MINUTE);
        assert!(sign_in(&accounts, "owner", PASSWORD, ME).await.is_ok());
    }

    #[tokio::test]
    async fn failures_from_many_addresses_do_not_lock_the_owner_out() {
        let (accounts, _, _dir) = store();
        for n in 0..60u8 {
            let from = IpAddr::V4(Ipv4Addr::new(10, 0, 1, n));
            assert_eq!(
                sign_in(&accounts, "owner", "wrong password!", from)
                    .await
                    .err()
                    .unwrap(),
                SignInError::Wrong
            );
        }
        assert!(sign_in(&accounts, "owner", PASSWORD, ME).await.is_ok());
    }

    #[test]
    fn a_v6_address_counts_as_its_64_and_a_mapped_one_as_its_v4() {
        let (accounts, _, _dir) = store();
        let at = |last: u16| IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 0, 0, 0, last));
        for n in 0..PER_ADDRESS as u16 {
            assert!(accounts.admit(at(n + 1)).is_ok());
        }
        // Another address of the same /64 is the same client; another /64 is not.
        assert!(matches!(accounts.admit(at(99)), Err(SignInError::Limited { .. })));
        assert!(
            accounts
                .admit(IpAddr::V6(std::net::Ipv6Addr::new(
                    0x2001, 0xdb8, 1, 3, 0, 0, 0, 1
                )))
                .is_ok()
        );
        let mapped = IpAddr::V6(Ipv4Addr::new(10, 0, 0, 5).to_ipv6_mapped());
        for _ in 0..PER_ADDRESS {
            assert!(accounts.admit(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))).is_ok());
        }
        assert!(matches!(accounts.admit(mapped), Err(SignInError::Limited { .. })));
    }

    #[test]
    fn a_full_table_forgets_addresses_that_are_not_locked_before_those_that_are() {
        let (accounts, _, _dir) = store();
        let guesser = IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1));
        accounts.lock().per_address.insert(guesser, {
            let mut address = Address::new(accounts.clock.now());
            address.locked_until = Some(accounts.clock.now() + LOCKOUT);
            // The oldest failure of all, so that age alone would evict it.
            address.last_failure = UNIX_EPOCH;
            address
        });
        for n in 0..MAX_ADDRESSES as u32 + 50 {
            let _ = accounts.admit(IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + n)));
        }
        assert!(accounts.lock().per_address.contains_key(&guesser));
        assert!(matches!(
            accounts.admit(guesser),
            Err(SignInError::Limited { .. })
        ));
    }

    #[test]
    fn the_table_of_addresses_is_capped_and_the_tick_prunes_idle_ones() {
        let (accounts, clock, _dir) = store();
        for n in 0..MAX_ADDRESSES as u32 + 50 {
            let from = IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + n));
            let _ = accounts.admit(from);
            assert!(accounts.lock().per_address.len() <= MAX_ADDRESSES);
        }
        assert_eq!(accounts.lock().per_address.len(), MAX_ADDRESSES);
        accounts.refresh();
        assert_eq!(accounts.lock().per_address.len(), MAX_ADDRESSES);
        clock.advance(MINUTE * 2);
        accounts.refresh();
        assert!(accounts.lock().per_address.is_empty());
    }

    #[tokio::test]
    async fn ten_failures_in_a_row_lock_that_address_for_fifteen_minutes_and_no_other() {
        let (accounts, clock, _dir) = store();
        let guesser = IpAddr::V4(Ipv4Addr::new(10, 0, 3, 1));
        for _ in 0..10 {
            // Spread out, so that the rate limit is not what stops the sign-in.
            clock.advance(Duration::from_secs(30));
            assert_eq!(
                sign_in(&accounts, "owner", "wrong password!", guesser)
                    .await
                    .err()
                    .unwrap(),
                SignInError::Wrong
            );
        }
        let locked = sign_in(&accounts, "owner", PASSWORD, guesser)
            .await
            .err()
            .unwrap();
        assert!(
            matches!(locked, SignInError::Limited { retry_after } if retry_after > Duration::from_secs(14 * 60))
        );
        // The owner, from elsewhere, is not affected.
        let owner = IpAddr::V4(Ipv4Addr::new(10, 9, 9, 9));
        assert!(sign_in(&accounts, "owner", PASSWORD, owner).await.is_ok());
        clock.advance(Duration::from_secs(15 * 60 - 1));
        assert!(matches!(
            sign_in(&accounts, "owner", PASSWORD, guesser).await,
            Err(SignInError::Limited { .. })
        ));
        clock.advance(Duration::from_secs(1));
        assert!(sign_in(&accounts, "owner", PASSWORD, guesser).await.is_ok());
    }

    #[tokio::test]
    async fn a_two_step_secret_that_is_short_or_unreadable_never_lets_anyone_in() {
        let (accounts, clock, dir) = store();
        assert!(matches!(
            accounts.set_totp(Some(b"short")),
            Err(AccountError::Invalid(_))
        ));
        assert!(!accounts.has_totp());
        // A damaged file: the secret is empty, so the code of an empty key would be guessable.
        let path = dir.path().join("account.json");
        let mut account: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        account["totp"] = serde_json::json!({ "secret": "", "last_step": null });
        std::fs::write(&path, serde_json::to_vec(&account).unwrap()).unwrap();
        let code = totp::code(b"", secs(clock.now()) / totp::STEP_SECS);
        let attempt = accounts.sign_in("owner", PASSWORD, Some(&code), ME, "t").await;
        assert_eq!(attempt.err().unwrap(), SignInError::Wrong);
        account["totp"] = serde_json::json!({ "secret": "!!not base64!!", "last_step": null });
        std::fs::write(&path, serde_json::to_vec(&account).unwrap()).unwrap();
        let attempt = accounts.sign_in("owner", PASSWORD, Some("123456"), ME, "t").await;
        assert_eq!(attempt.err().unwrap(), SignInError::Wrong);
    }

    #[tokio::test]
    async fn a_code_is_asked_for_once_two_step_is_on_and_works_once() {
        let (accounts, clock, _dir) = store();
        let secret = b"12345678901234567890";
        accounts.set_totp(Some(secret)).unwrap();
        assert_eq!(
            sign_in(&accounts, "owner", PASSWORD, ME).await.err().unwrap(),
            SignInError::NeedsTotp
        );
        let step = secs(clock.now()) / totp::STEP_SECS;
        let code = totp::code(secret, step);
        let wrong = accounts.sign_in("owner", PASSWORD, Some("000000"), ME, "t").await;
        assert_eq!(wrong.err().unwrap(), SignInError::Wrong);
        let elsewhere = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 7));
        assert!(
            accounts
                .sign_in("owner", PASSWORD, Some(&code), elsewhere, "t")
                .await
                .is_ok()
        );
        // The same code is not taken again.
        let again = accounts
            .sign_in("owner", PASSWORD, Some(&code), elsewhere, "t")
            .await;
        assert_eq!(again.err().unwrap(), SignInError::Wrong);
    }

    #[tokio::test]
    async fn wrong_codes_stop_codes_for_the_account_whatever_the_address() {
        let (accounts, clock, _dir) = store();
        let secret = b"12345678901234567890";
        accounts.set_totp(Some(secret)).unwrap();
        let from = |n: u8| IpAddr::V4(Ipv4Addr::new(10, 0, 5, n));
        for n in 0..CODE_FREE as u8 {
            let wrong = accounts
                .sign_in("owner", PASSWORD, Some("000000"), from(n), "t")
                .await;
            assert_eq!(wrong.err().unwrap(), SignInError::Wrong);
        }
        // The right code from a fresh address is refused for now.
        let code = totp::code(secret, secs(clock.now()) / totp::STEP_SECS);
        let refused = accounts
            .sign_in("owner", PASSWORD, Some(&code), from(100), "t")
            .await;
        assert!(matches!(refused, Err(SignInError::Limited { retry_after }) if retry_after > Duration::ZERO));
        // After the delay it is taken; one more wrong code doubles the next delay.
        clock.advance(CODE_DELAY);
        let code = totp::code(secret, secs(clock.now()) / totp::STEP_SECS);
        assert!(
            accounts
                .sign_in("owner", PASSWORD, Some(&code), from(101), "t")
                .await
                .is_ok()
        );
        for n in 0..=CODE_FREE as u8 {
            let _ = accounts
                .sign_in("owner", PASSWORD, Some("000000"), from(110 + n), "t")
                .await;
            clock.advance(CODE_DELAY_MAX);
        }
        // A success ended the run, so five more wrong ones are needed again, not one.
        let code = totp::code(secret, secs(clock.now()) / totp::STEP_SECS);
        assert!(
            accounts
                .sign_in("owner", PASSWORD, Some(&code), from(120), "t")
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn another_process_that_revokes_signs_this_one_out_and_a_new_password_does_too() {
        let (accounts, clock, dir) = store();
        let signed = sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        // `azazel serve sessions --revoke-all` is another process with its own `Accounts`.
        let other = Accounts::open(dir.path(), clock.clone(), Duration::from_secs(3600)).unwrap();
        other.revoke_all().unwrap();
        accounts.refresh();
        assert!(signed.session.cancel.is_cancelled());
        assert!(accounts.session(&signed.token).is_none());

        let again = sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        other.reset_password("a new long password").unwrap();
        accounts.refresh();
        assert!(again.session.cancel.is_cancelled());
        assert!(sign_in(&accounts, "owner", PASSWORD, ME).await.is_err());
        assert!(
            sign_in(&accounts, "owner", "a new long password", ME)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn two_stores_on_one_directory_never_lose_each_others_writes() {
        let (accounts, clock, dir) = store();
        let other = Arc::new(Accounts::open(dir.path(), clock.clone(), Duration::from_secs(3600)).unwrap());
        let mine = accounts;
        let work = |store: Arc<Accounts>| {
            std::thread::spawn(move || {
                for _ in 0..30 {
                    store.fail(ME, "t", "x");
                }
            })
        };
        let (a, b) = (work(mine.clone()), work(other.clone()));
        a.join().unwrap();
        b.join().unwrap();
        // Each failure is one history entry: none was written over by the other process.
        mine.refresh();
        assert_eq!(mine.history().len(), HISTORY.min(60));
        let seeded = Accounts::open(dir.path(), clock, Duration::from_secs(3600)).unwrap();
        assert!(!seeded.seed("owner", "another long password").unwrap());
    }

    #[test]
    fn a_sign_in_checked_against_the_old_password_does_not_outlive_a_password_change() {
        let (accounts, _, _dir) = store();
        let verified = accounts.load_account().unwrap().unwrap().hash;
        let session = |id: &str| SessionRecord {
            id: id.into(),
            created: accounts.clock.now(),
            last_used: accounts.clock.now(),
            expires: accounts.clock.now() + Duration::from_secs(60),
            agent: String::new(),
            address: String::new(),
            cancel: CancellationToken::new(),
            renewed: false,
        };
        // The password was verified, then `azazel serve password` ran, then the sign-in finished.
        accounts.reset_password("a new long password").unwrap();
        let result = accounts.push_session(&verified, "h1".into(), session("stale"), ME, "t");
        assert_eq!(result, Err(SignInError::Wrong));
        assert!(accounts.sessions().is_empty());
        // Against the current password it is kept.
        let current = accounts.load_account().unwrap().unwrap().hash;
        accounts
            .push_session(&current, "h2".into(), session("fresh"), ME, "t")
            .unwrap();
        assert_eq!(accounts.sessions().len(), 1);
    }

    #[tokio::test]
    async fn changing_the_password_needs_the_old_one() {
        let (accounts, clock, _dir) = store();
        let mine = sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        let elsewhere = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
        let other = sign_in(&accounts, "owner", PASSWORD, elsewhere).await.unwrap();
        assert_eq!(
            accounts
                .set_password(ME, "t", "not it at all!", "a new long password")
                .await
                .err(),
            Some(AccountError::Wrong)
        );
        assert!(matches!(
            accounts.set_password(ME, "t", PASSWORD, "short").await,
            Err(AccountError::Invalid(_))
        ));
        let renewed = accounts
            .set_password(ME, "t", PASSWORD, "a new long password")
            .await
            .unwrap();
        // Every session ends, the caller's too; the caller is signed in again with a new token.
        assert!(accounts.session(&mine.token).is_none());
        assert!(accounts.session(&other.token).is_none());
        assert!(other.session.cancel.is_cancelled() && mine.session.cancel.is_cancelled());
        assert!(accounts.session(&renewed.token).is_some());
        assert!(!renewed.session.cancel.is_cancelled());
        assert_eq!(accounts.sessions().len(), 1);
        // Guessing the old password is limited like signing in.
        for _ in 0..4 {
            assert_eq!(
                accounts
                    .set_password(ME, "t", "not it at all!", "another long password")
                    .await
                    .err(),
                Some(AccountError::Wrong)
            );
        }
        assert!(matches!(
            accounts
                .set_password(ME, "t", "a new long password", "another long password")
                .await,
            Err(AccountError::Limited { .. })
        ));
        clock.advance(MINUTE);
        assert!(
            sign_in(&accounts, "owner", "a new long password", ME)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn a_sign_in_waiting_for_the_store_lock_does_not_stop_the_runtime() {
        let (accounts, _, _dir) = store();
        let held = accounts.file_lock().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        let ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counting = ticks.clone();
        let ticker = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(20)).await;
                counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        assert!(sign_in(&accounts, "owner", PASSWORD, ME).await.is_ok());
        ticker.abort();
        release.join().unwrap();
        assert!(ticks.load(std::sync::atomic::Ordering::SeqCst) >= 3);
    }

    #[tokio::test]
    async fn the_history_keeps_the_last_fifty_of_each_kind() {
        let (accounts, clock, _dir) = store();
        for n in 0..55u32 {
            clock.advance(Duration::from_secs(61));
            let _ = sign_in(
                &accounts,
                "owner",
                if n % 2 == 0 { PASSWORD } else { "wrong password!" },
                ME,
            )
            .await;
        }
        let history = accounts.history();
        assert_eq!(history.len(), 55);
        assert!(history[0].at > history[1].at);
        assert!(history.iter().any(|h| h.ok) && history.iter().any(|h| !h.ok));
    }

    #[tokio::test]
    async fn failures_do_not_push_successes_out_of_the_history() {
        let (accounts, clock, _dir) = store();
        for _ in 0..3 {
            clock.advance(MINUTE);
            sign_in(&accounts, "owner", PASSWORD, ME).await.unwrap();
        }
        for _ in 0..HISTORY + 20 {
            accounts.fail(ME, "t", "wrong");
        }
        let history = accounts.history();
        assert_eq!(history.iter().filter(|h| h.ok).count(), 3);
        assert_eq!(history.iter().filter(|h| !h.ok).count(), HISTORY);
    }
}
