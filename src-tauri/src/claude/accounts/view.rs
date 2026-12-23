//! The accounts as clients see them: `GET /api/accounts` and the `accounts`
//! WebSocket frame (docs/ACCOUNTS.md §4.4). Never a secret: a token account
//! says whether its token is stored here, not what it is; the link of a
//! running sign-in is only in the desktop's own read.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

use serde::Serialize;

use super::capture::{CaptureView, SignInKind, SignInView};
use super::identity::{self, IdentityWarning};
use super::{AccountDefaults, AccountKind, CopyConsent, DEFAULT_ID};
use crate::claude::model::AccountRef;
use crate::claude::secrets::SecretStoreKind;
use crate::state::AppState;

/// What needs the user's attention on an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Attention {
    /// A token account whose token is not stored on this machine.
    TokenMissing,
    /// A session of it failed to authenticate.
    AuthFailed,
    /// `claude auth status` says it is signed out.
    SignedOut,
    /// The sign-in could not be checked.
    CheckFailed,
}

/// A `claude setup-token` token lasts a year from when it was made.
pub const TOKEN_LIFETIME_MS: i64 = 365 * 24 * 3600 * 1000;

/// When an account's sign-in ends, and what that is known from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Expiry {
    /// When (ms).
    pub at: i64,
    pub from: ExpiryFrom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpiryFrom {
    /// Claude Code's own end of its stored sign-in (`claude auth status`,
    /// `loginExpiresAt`): a browser sign-in.
    ClaudeCode,
    /// A year after Mother Claude's own `claude setup-token` run made the
    /// token.
    TokenMade,
    /// A year after the token was saved here: at the latest, as it may
    /// have been made before.
    TokenSaved,
}

/// When `a`'s sign-in ends, as far as anyone here can tell: Claude Code's
/// own time for a directory account's sign-in, a year from its token for a
/// token account (Claude Code knows no end of a token).
pub fn expiry(
    a: &super::Account,
    auth: Option<&crate::claude::auth::AuthStatus>,
) -> Option<Expiry> {
    match a.kind {
        AccountKind::Token => {
            let (from, t) = match (a.token_made_at, a.token_saved_at) {
                (Some(made), _) => (ExpiryFrom::TokenMade, made),
                (None, Some(saved)) => (ExpiryFrom::TokenSaved, saved),
                (None, None) => return None,
            };
            Some(Expiry {
                at: t.saturating_add(TOKEN_LIFETIME_MS),
                from,
            })
        }
        AccountKind::Directory => auth
            .filter(|x| x.logged_in)
            .and_then(|x| x.login_expires_at)
            .map(|at| Expiry {
                at,
                from: ExpiryFrom::ClaudeCode,
            }),
    }
}

/// One account.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: String,
    pub name: String,
    pub kind: AccountKind,
    pub is_default: bool,
    /// Its config directory (the Default's as resolved; none for a token
    /// account, which uses the Default's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    pub color: String,
    pub created_at: i64,
    pub signed_in: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attention: Option<Attention>,
    /// Claude refused this account's last turn for the account itself (its
    /// subscription, a hold, …), until a turn of it works.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<super::status::Refusal>,
    /// When its sign-in ends, when that is known ([`expiry`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<Expiry>,
    pub checking: bool,
    /// A `claude auth login` of this account runs.
    pub signing_in: bool,
    /// A token account's token is in this machine's secret store.
    pub token_stored: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hooks_plugin: Option<String>,
    /// Live sessions (only in `GET /accounts`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<u32>,
    /// A `setup-token` run, running or last finished, as the token routes
    /// show it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<CaptureView>,
    /// The account's sign-in (a login or a token run), running or last
    /// finished (docs/ACCOUNTS.md §15.2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignInView>,
    /// Who it signed in as is not who it was, or is another account's
    /// Claude account too (docs/ACCOUNTS.md §15.3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_warning: Option<IdentityWarning>,
}

/// The registry as clients see it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsView {
    pub accounts: Vec<AccountView>,
    pub defaults: AccountDefaults,
    pub copy_consent: Vec<CopyConsent>,
    /// Where secrets are kept on this machine.
    pub secret_store: SecretStoreKind,
    /// This build can run sign-ins (`claude auth login`, `claude
    /// setup-token`) in a terminal itself.
    pub token_capture: bool,
}

/// The Default's hooks plugin, as foreign control last saw it.
fn default_plugin_state(state: &AppState) -> Option<String> {
    state.plugin.summary().map(str::to_string)
}

/// Live sessions per account in the current snapshot (Claude's: a ChatGPT
/// conversation runs under none of them).
pub async fn live_counts(state: &AppState) -> HashMap<String, u32> {
    let mut out = HashMap::new();
    for s in state
        .snapshot
        .read()
        .await
        .sessions
        .iter()
        .filter(|s| s.live && s.is_claude())
    {
        let id = s
            .account
            .as_ref()
            .map_or(DEFAULT_ID, |a| a.id.as_str())
            .to_string();
        *out.entry(id).or_insert(0) += 1;
    }
    out
}

/// Build the view. `desktop`: include a sign-in's link.
pub fn build(state: &AppState, desktop: bool, live: Option<&HashMap<String, u32>>) -> AccountsView {
    let reg = state.accounts.snapshot();
    let runtime = &state.accounts.runtime;
    let mut warnings = identity::warnings(&reg, &state.accounts.current_identities(&reg));
    let accounts = reg
        .accounts
        .iter()
        .map(|a| {
            let status = runtime.status(&a.id);
            let auth = status.auth.as_ref();
            let token_stored = a.kind == AccountKind::Token && state.accounts.has_token(&a.id);
            let dir = match (&a.kind, &a.dir) {
                (AccountKind::Directory, Some(d)) => Some(d.to_string_lossy().into_owned()),
                _ if a.is_default() => Some(
                    state
                        .accounts
                        .default_home()
                        .base()
                        .to_string_lossy()
                        .into_owned(),
                ),
                _ => None,
            };
            let attention = if a.kind == AccountKind::Token && !token_stored {
                Some(Attention::TokenMissing)
            } else if status.auth_failed {
                Some(Attention::AuthFailed)
            } else {
                match auth {
                    Some(x) if x.error.is_some() => Some(Attention::CheckFailed),
                    Some(x) if !x.logged_in => Some(Attention::SignedOut),
                    _ => None,
                }
            };
            let job = runtime.sign_in(&a.id);
            let signing_in = job
                .as_ref()
                .is_some_and(|j| j.kind == SignInKind::Login && j.is_running());
            let capture = job
                .as_ref()
                .filter(|j| j.kind == SignInKind::Token)
                .map(|j| {
                    let v = j.capture_view();
                    if desktop {
                        v
                    } else {
                        v.public()
                    }
                });
            let sign_in = job.as_ref().map(|j| {
                let v = j.view();
                if desktop {
                    v
                } else {
                    v.public()
                }
            });
            AccountView {
                id: a.id.clone(),
                name: a.name.clone(),
                kind: a.kind,
                is_default: a.is_default(),
                dir,
                color: a.color_or_default().to_string(),
                created_at: a.created_at,
                signed_in: auth.is_some_and(|x| x.logged_in) && !status.auth_failed,
                email: auth.and_then(|x| x.email.clone()),
                subscription: auth.and_then(|x| x.subscription_type.clone()),
                auth_method: auth.and_then(|x| x.auth_method.clone()),
                auth_error: auth.and_then(|x| x.error.clone()),
                attention,
                refused: status.refused.clone(),
                expires: expiry(a, auth),
                checking: status.checking,
                signing_in,
                token_stored,
                hooks_plugin: if a.is_default() {
                    default_plugin_state(state)
                } else {
                    a.hooks_plugin.clone()
                },
                live: live.map(|l| l.get(&a.id).copied().unwrap_or(0)),
                capture,
                sign_in,
                identity_warning: warnings.remove(&a.id),
            }
        })
        .collect();
    AccountsView {
        accounts,
        defaults: reg.defaults.clone(),
        copy_consent: reg.copy_consent.clone(),
        secret_store: state.accounts.secret_store().kind(),
        token_capture: super::capture::AVAILABLE,
    }
}

/// `GET /api/accounts`.
pub async fn view(state: &AppState, desktop: bool) -> AccountsView {
    let live = live_counts(state).await;
    build(state, desktop, Some(&live))
}

fn hash_of(v: &AccountsView) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(v).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// Send the `accounts` frame when what every client sees changed. With only
/// the Default nothing is sent (goal 7: a v0.4 setup gets exactly the frames
/// it always got — its sign-in trouble shows the way it always did), except
/// the one frame that tells clients the other accounts are gone.
pub async fn publish(state: &AppState) {
    let default_only = state.accounts.is_default_only();
    let view = build(state, false, None);
    let hash = hash_of(&view);
    {
        let mut last = state
            .accounts
            .runtime
            .last_published
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if default_only {
            // `None`: no frame since the last one with other accounts.
            if last.take().is_none() {
                return;
            }
        } else {
            if *last == Some(hash) {
                return;
            }
            *last = Some(hash);
        }
    }
    crate::server::ws::publish_accounts(state, view);
}

/// The frame a connecting client gets (none while only the Default exists,
/// so a v0.4 setup sends exactly what it always sent).
pub fn connect_frame(state: &AppState) -> Option<AccountsView> {
    (!state.accounts.is_default_only()).then(|| build(state, false, None))
}

/// A session's account chip. `None` while only the Default exists (goal 7:
/// every response as before).
pub fn account_ref(state: &AppState, id: &str) -> Option<AccountRef> {
    let refs = account_refs(state);
    refs.get(id).or_else(|| refs.get(DEFAULT_ID)).cloned()
}

/// The chip of a session that runs with a token no account holds.
fn unregistered_ref() -> AccountRef {
    AccountRef {
        id: super::UNREGISTERED_TOKEN_ID.to_string(),
        name: "Token (unregistered)".to_string(),
        color: "#94a3b8".to_string(),
        kind: AccountKind::Token,
    }
}

/// Every account's chip by account id, for labelling many sessions at once.
/// Empty while only the Default exists.
pub fn account_refs(state: &AppState) -> BTreeMap<String, AccountRef> {
    let reg = state.accounts.snapshot();
    if reg.is_default_only() {
        return BTreeMap::new();
    }
    let mut refs: BTreeMap<String, AccountRef> = reg
        .accounts
        .iter()
        .map(|a| {
            (
                a.id.clone(),
                AccountRef {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    color: a.color_or_default().to_string(),
                    kind: a.kind,
                },
            )
        })
        .collect();
    refs.insert(super::UNREGISTERED_TOKEN_ID.to_string(), unregistered_ref());
    refs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::auth::AuthStatus;

    fn account(kind: AccountKind) -> super::super::Account {
        let mut a: super::super::Account = serde_json::from_value(serde_json::json!({
            "id": "acc_0123456789ab", "name": "A", "kind": kind,
        }))
        .unwrap();
        a.created_at = 1;
        a
    }

    fn signed_in(ends: Option<i64>) -> AuthStatus {
        AuthStatus {
            logged_in: true,
            login_expires_at: ends,
            ..Default::default()
        }
    }

    #[test]
    fn a_browser_sign_in_ends_when_claude_code_says() {
        let a = account(AccountKind::Directory);
        assert_eq!(
            expiry(&a, Some(&signed_in(Some(5_000)))),
            Some(Expiry {
                at: 5_000,
                from: ExpiryFrom::ClaudeCode
            })
        );
        // No time from Claude Code (an API key), no check yet, or signed
        // out: nothing to say.
        assert_eq!(expiry(&a, Some(&signed_in(None))), None);
        assert_eq!(expiry(&a, None), None);
        let out = AuthStatus {
            login_expires_at: Some(5_000),
            ..Default::default()
        };
        assert_eq!(expiry(&a, Some(&out)), None);
    }

    #[test]
    fn a_token_ends_a_year_after_it_was_made_or_at_the_latest_after_it_was_saved() {
        let mut t = account(AccountKind::Token);
        assert_eq!(expiry(&t, None), None, "saved before the time was kept");
        t.token_saved_at = Some(1_000);
        assert_eq!(
            expiry(&t, None),
            Some(Expiry {
                at: 1_000 + TOKEN_LIFETIME_MS,
                from: ExpiryFrom::TokenSaved
            })
        );
        t.token_made_at = Some(1_000);
        assert_eq!(
            expiry(&t, Some(&signed_in(Some(9)))),
            Some(Expiry {
                at: 1_000 + TOKEN_LIFETIME_MS,
                from: ExpiryFrom::TokenMade
            }),
            "Claude Code knows no end of a token"
        );
        let v = serde_json::to_value(expiry(&t, None)).unwrap();
        assert_eq!(v["from"], "tokenMade");
    }
}
