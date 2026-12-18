//! GitDash's own signed-in accounts: which repositories they cover, and what the list says about
//! the ones that are missing.
//!
//! The engine keeps the store. Git asks it for a credential by the remote's host and account, so
//! a repository is covered by a sign-in for exactly that account, or for its whole host.

pub mod sign_in;

use crate::repository::{identity, state};
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;

/// One signed-in account, without its secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CredentialAccount {
    /// The store key, such as `https://github.com/ada`.
    pub scope: String,
    pub host: String,
    /// Absent for a credential that covers its whole host.
    pub owner: Option<String>,
    pub username: String,
}

impl CredentialAccount {
    /// The account a store key names.
    pub fn of(scope: &str, username: &str) -> Self {
        let without_scheme = scope.split_once("://").map_or(scope, |(_, rest)| rest);
        let (host, owner) = match without_scheme.split_once('/') {
            Some((host, owner)) if !owner.is_empty() => (host, Some(owner.to_string())),
            _ => (without_scheme, None),
        };
        Self {
            scope: scope.to_string(),
            host: host.to_string(),
            owner,
            username: username.to_string(),
        }
    }
}

/// The store key for a host and an owner, spelled exactly as the engine spells it.
///
/// Git reports whatever the remote URL spelled, and `GitHub.com/Ada` and `github.com/ada` are one
/// account, so both parts are folded as the engine folds them when it writes.
pub fn scope_of(host: &str, owner: &str) -> String {
    let base = format!("https://{}", host.to_lowercase());
    match owner.trim() {
        "" => base,
        owner => format!("{base}/{}", owner.to_lowercase()),
    }
}

/// The credential covering `host/owner`, the spelling a group and a row use, or none.
pub fn account_for<'a>(
    accounts: &'a [CredentialAccount],
    host_and_owner: &str,
) -> Option<&'a CredentialAccount> {
    let (host, owner) = host_and_owner
        .split_once('/')
        .unwrap_or((host_and_owner, ""));
    let find = |scope: String| accounts.iter().find(|account| account.scope == scope);
    find(scope_of(host, owner)).or_else(|| find(scope_of(host, "")))
}

/// A repository whose account GitDash holds no credential for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SignedOut {
    pub text: String,
    pub help: String,
}

impl SignedOut {
    /// Shown on every row, not only on the account heading: grouped by folder or pinned, one list
    /// mixes accounts, so the heading cannot say which rows can reach their remote.
    pub fn of(repo: &Repo, accounts: &[CredentialAccount]) -> Option<Self> {
        // A repository with no remote has no account to sign in to, so it is local rather than
        // signed out.
        let account = if identity::remote_account(repo).is_empty() {
            repo.remote.clone()
        } else {
            identity::owner(repo)
        };
        let missing = state::can_update(repo)
            && !account.is_empty()
            && may_need_sign_in(repo)
            && account_for(accounts, &account).is_none();
        missing.then(|| Self {
            text: "signed out".to_string(),
            help: format!(
                "GitDash has no credential for {account}. A public repository still fetches \
                 anonymously; a private one cannot be reached, and pushing will fail either way, \
                 until that account is signed in from its heading."
            ),
        })
    }
}

/// Whether the remote could ask for a credential at all.
pub(crate) fn may_need_sign_in(repo: &Repo) -> bool {
    !is_folder(&repo.remote_url)
}

/// A remote Git reaches on disk, where no credential applies. Git's own test: a `file://` URL,
/// or an address with no scheme whose first `/` comes before any `:` (a Windows drive letter
/// counts as a path).
fn is_folder(url: &str) -> bool {
    let url = url.trim();
    if let Some(scheme) = url.find("://") {
        return url[..scheme].eq_ignore_ascii_case("file");
    }
    let bytes = url.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    match (url.find(':'), url.find(['/', '\\'])) {
        _ if drive => true,
        (None, _) => !url.is_empty(),
        (Some(colon), Some(slash)) => slash < colon,
        (Some(_), None) => false,
    }
}

/// What the heading of an account's group offers about signing in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GroupSignIn {
    SignedIn {
        /// The menu item that forgets the credential.
        sign_out: String,
        scope: String,
    },
    SignedOut {
        label: String,
        help: String,
    },
}

impl GroupSignIn {
    /// Only an account group can carry a credential: a folder group holds repositories from any
    /// number of accounts, so one sign-in could not speak for it.
    pub fn of(account: &str, title: &str, accounts: &[CredentialAccount]) -> Self {
        match account_for(accounts, account) {
            Some(signed_in) => Self::SignedIn {
                sign_out: format!("Sign out of {}", signed_in.username),
                scope: signed_in.scope.clone(),
            },
            None => Self::SignedOut {
                label: "Sign in…".to_string(),
                help: format!(
                    "GitDash has no credential for {title}. Private repositories under this \
                     account cannot be fetched until it is signed in."
                ),
            },
        }
    }
}
