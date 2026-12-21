//! Keeping a stored login usable: a token with little time left is exchanged for a new one, once,
//! however many requests and processes want it at the same moment.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;

use super::{Call, LAST_REFRESH, OAuthError, Refusal, ask_userinfo, discover, fill, token_request};
use crate::credentials::{Credential, Credentials, now_ms};
use crate::error::AiError;
use crate::providers::presets::ProviderConfig;

/// A token with less than this left is refreshed before it is used.
pub const REFRESH_MARGIN: Duration = Duration::from_secs(5 * 60);

/// What a login keeps of its last renewal (`last_refresh`): when it was tried, whether it worked
/// and, when the provider turned the refresh token down, what it said.
fn refresh_note(ok: bool, refusal: Option<&Refusal>) -> Value {
    let mut note = serde_json::json!({ "at": now_ms(), "ok": ok });
    if let (Some(refusal), Some(fields)) = (refusal, note.as_object_mut())
        && let Ok(error) = serde_json::to_value(refusal)
    {
        fields.insert("error".to_string(), error);
    }
    note
}

/// The refusal that a failed renewal left in the login's note, when asking again is pointless.
/// It stays until a new sign-in replaces the login, or a renewal that works replaces the note.
fn standing_refusal(extra: &BTreeMap<String, Value>) -> Option<Refusal> {
    let note = extra.get(LAST_REFRESH)?;
    if note.get("ok")?.as_bool()? {
        return None;
    }
    let refusal: Refusal = serde_json::from_value(note.get("error")?.clone()).ok()?;
    refusal.is_final().then_some(refusal)
}

/// Notes on the stored login that its renewal failed, so that `azazel login --status` can say so,
/// with the provider's refusal when there was one. The token itself is left as it is. The caller
/// holds the lock on `auth.json`.
fn note_failed(
    credentials: &Credentials,
    entries: &mut BTreeMap<String, Credential>,
    key: &str,
    refusal: Option<&Refusal>,
) {
    if let Some(Credential::OAuth { extra, .. }) = entries.get_mut(key) {
        extra.insert(LAST_REFRESH.to_string(), refresh_note(false, refusal));
        if let Err(e) = credentials.write_entries(entries) {
            tracing::warn!("could not note the failed refresh of {key}: {e}");
        }
    }
}

/// The account fields of a stored login, as a header can use them.
fn fields(extra: &BTreeMap<String, Value>) -> BTreeMap<String, String> {
    extra
        .iter()
        .filter_map(|(name, value)| match value {
            Value::String(text) => Some((name.clone(), text.clone())),
            other => other.as_i64().map(|number| (name.clone(), number.to_string())),
        })
        .collect()
}

/// The access token of the login stored under `key` and the account fields kept with it, as
/// they are: `None` when there is no login there or its token has run out (or does within
/// half a minute). Nothing is renewed.
pub(crate) fn stored_login(
    credentials: &Credentials,
    key: &str,
) -> Option<(String, BTreeMap<String, String>)> {
    match credentials.load().get(key) {
        Some(Credential::OAuth {
            access,
            expires,
            extra,
            ..
        }) if *expires > now_ms() + 30_000 => Some((access.clone(), fields(extra))),
        _ => None,
    }
}

/// What `refresh_login` found or did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renewal {
    /// The access token had more than the asked time left and was left alone. `expires` is when it
    /// runs out, in Unix milliseconds (as stored, less the skew).
    NotDue { expires: u64 },
    /// The refresh token was exchanged and the new login written. `expires` is the new token's end.
    Renewed { expires: u64 },
}

/// The access token of the login stored under `key` (an account of `provider`) and the account
/// fields kept with it, refreshed first when the token is about to expire.
pub(crate) async fn fresh_login(
    credentials: &Credentials,
    provider: &ProviderConfig,
    key: &str,
) -> Result<(String, BTreeMap<String, String>), AiError> {
    renew(credentials, provider, key, REFRESH_MARGIN, false)
        .await
        .map(|(access, fields, _)| (access, fields))
}

/// Renews the login stored under `key` when its access token has `within` or less left, with no
/// request to a model: what `azazel auth refresh` does. Unlike a request's renewal it never
/// answers from a token that still works: a refused or failed renewal is an error, because the
/// point of asking early is to learn that the refresh token is still good while there is time to
/// sign in again. It takes the same lock as every other renewal and reads the file again once it
/// holds it, so it cannot race a request in this or another process.
pub async fn refresh_login(
    credentials: &Credentials,
    provider: &ProviderConfig,
    key: &str,
    within: Duration,
) -> Result<Renewal, AiError> {
    renew(credentials, provider, key, within, true)
        .await
        .map(|(_, _, renewal)| renewal)
}

/// `fresh_login` and `refresh_login`: `strict` is the second's refusal to fall back on a token that
/// still works.
async fn renew(
    credentials: &Credentials,
    provider: &ProviderConfig,
    key: &str,
    within: Duration,
    strict: bool,
) -> Result<(String, BTreeMap<String, String>, Renewal), AiError> {
    let id = &provider.id;
    // `cause` is what the provider said when it refused the refresh token, which the person is
    // told so that a dead sign-in names its reason.
    let expired = |cause: Option<&Refusal>| {
        let said = cause.map_or_else(String::new, |refusal| {
            format!(" (the provider refused it: {refusal})")
        });
        AiError::Auth(
            match key
                .strip_prefix(id.as_str())
                .and_then(|rest| rest.strip_prefix('#'))
            {
                Some(label) => {
                    format!(
                        "login for {id} (account {label}) has expired: run `azazel login {id} --as {label}`{said}"
                    )
                }
                None => format!("login for {id} has expired: run `azazel login {id}`{said}"),
            },
        )
    };
    // The stored login when its access token is good for at least `margin` more milliseconds, and
    // when it runs out.
    let usable = |entry: Option<&Credential>, margin: u64| match entry {
        Some(Credential::OAuth {
            access,
            expires,
            extra,
            ..
        }) if *expires > now_ms() + margin => Some((access.clone(), fields(extra), *expires)),
        _ => None,
    };
    // A token that works but is not due is answered as it is; `still_good` is the same with no margin.
    let as_is = |(access, fields, expires): (String, BTreeMap<String, String>, u64)| {
        (access, fields, Renewal::NotDue { expires })
    };
    let margin = within.as_millis() as u64;
    if let Some(login) = usable(credentials.load().get(key), margin) {
        return Ok(as_is(login));
    }

    // One refresh at a time in this process, and the file lock keeps other processes out. Whoever
    // waited reads the file again: the one that held the lock has usually refreshed already.
    let _turn = credentials.refreshing().lock().await;
    let lock = credentials.lock_file().await.map_err(|e| {
        AiError::Auth(format!(
            "could not lock {}: {e}",
            credentials.auth_file().display()
        ))
    })?;
    let mut entries = credentials.load();
    let stored = entries.get(key);
    if let Some(login) = usable(stored, margin) {
        return Ok(as_is(login));
    }
    // What a failed renewal may fall back on: nothing when the caller asked to know.
    let still_good = usable(stored, 0).filter(|_| !strict);
    let (Some(Credential::OAuth { refresh, .. }), Some(settings)) = (stored, &provider.oauth) else {
        return still_good.map(as_is).ok_or_else(|| expired(None));
    };
    if refresh.is_empty() {
        return still_good.map(as_is).ok_or_else(|| expired(None));
    }
    // A refresh token the provider has refused is not sent again: every try is another failed
    // request against the provider's limits, and the answer cannot change. The note says why.
    if let Some(Credential::OAuth { extra, .. }) = stored
        && let Some(refusal) = standing_refusal(extra)
    {
        return still_good.map(as_is).ok_or_else(|| expired(Some(&refusal)));
    }
    let refresh = refresh.clone();
    let (client_id, client_secret) = settings
        .client()
        .map_err(|why| AiError::Auth(format!("[providers.{id}.oauth]: {why}")))?;
    let (configured, body, headers) = settings.refresh_call();
    // A provider that publishes a discovery document is asked again: the token endpoint it hands
    // out can move between the login and the first refresh.
    let discovered =
        settings.discovery_url.is_some() && settings.refresh.as_ref().is_none_or(|r| r.url.is_none());
    let url = match discovered {
        true => match discover(credentials.http(), settings).await {
            Ok((token, _)) => token,
            Err(e) => {
                note_failed(credentials, &mut entries, key, None);
                return Err(AiError::Network(format!(
                    "could not reach the login server of {id}: {e}"
                )));
            }
        },
        false => configured.to_string(),
    };
    // A token endpoint that depends on what the login was told (a Snowflake account) is filled
    // from the fields kept with it.
    let held = match stored {
        Some(Credential::OAuth { extra, .. }) => fields(extra),
        _ => BTreeMap::new(),
    };
    let vars: Vec<(&str, &str)> = held.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    let url = fill(&url, &vars);
    let mut params = vec![
        ("grant_type".to_string(), "refresh_token".to_string()),
        ("refresh_token".to_string(), refresh.clone()),
        ("client_id".to_string(), client_id.clone()),
    ];
    if !client_secret.is_empty() {
        params.push(("client_secret".to_string(), client_secret));
    }
    if let Some(extra) = &settings.refresh {
        let vars = [
            ("refresh_token", refresh.as_str()),
            ("client_id", client_id.as_str()),
        ];
        for (name, template) in &extra.params {
            params.push((name.clone(), fill(template, &vars)));
        }
    }
    let call = Call {
        url: &url,
        body,
        params,
        headers,
    };
    match token_request(credentials.http(), &call, settings.refresh_credential()).await {
        Ok(mut tokens) => {
            // The account endpoint is asked again only when the provider says a refreshed token
            // can belong to a different account or region than the one stored.
            if let Some(userinfo) = settings.refresh.as_ref().and_then(|r| r.userinfo.as_ref())
                && let Err(e) = ask_userinfo(credentials.http(), userinfo, &mut tokens).await
            {
                note_failed(credentials, &mut entries, key, None);
                return Err(AiError::Network(format!(
                    "could not read the account of {id}: {e}"
                )));
            }
            let mut renewed = tokens.into_credential(stored);
            if let Credential::OAuth { extra, .. } = &mut renewed {
                extra.insert(LAST_REFRESH.to_string(), refresh_note(true, None));
            }
            let login = match &renewed {
                Credential::OAuth {
                    access,
                    extra,
                    expires,
                    ..
                } => (
                    access.clone(),
                    fields(extra),
                    Renewal::Renewed { expires: *expires },
                ),
                Credential::ApiKey { key } => (
                    key.clone(),
                    BTreeMap::new(),
                    Renewal::Renewed { expires: u64::MAX },
                ),
            };
            entries.insert(key.to_string(), renewed);
            credentials.write_entries(&entries).map_err(|e| {
                AiError::Auth(format!(
                    "could not write {}: {e}",
                    credentials.auth_file().display()
                ))
            })?;
            drop(lock);
            Ok(login)
        }
        // Whatever went wrong, the token in hand still works for a while. After that, a refresh
        // token the server no longer accepts means signing in again; anything else may pass.
        Err(why) => {
            let refusal = match &why {
                OAuthError::Refused {
                    status,
                    code,
                    description,
                } => Some(Refusal::new(*status, code, description)),
                _ => None,
            };
            if let Some(refusal) = &refusal {
                tracing::warn!("the refresh token of {key} was refused: {refusal}");
            }
            note_failed(credentials, &mut entries, key, refusal.as_ref());
            still_good.map(as_is).ok_or_else(|| match (&refusal, why) {
                (Some(_), _) => expired(refusal.as_ref()),
                (None, other) => AiError::Network(format!("could not refresh the login for {id}: {other}")),
            })
        }
    }
}
