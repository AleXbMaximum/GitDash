//! Signing one account in, and what the sign-in dialog says.
//!
//! Two routes, because they serve different hosts. The browser route mints a token through
//! GitHub's device flow, so nothing secret is typed into GitDash: the user reads a short code and
//! enters it on a page they reached themselves. The token route covers every other host, and is
//! the only one when no OAuth client is registered.

use crate::phrase::Phrase;
use serde::Serialize;
use specta::Type;

/// GitHub's documented floor. Polling faster is what earns a `slow_down`.
pub const MINIMUM_INTERVAL_SECONDS: u32 = 5;

/// The wait before the next poll in seconds, never below what the server accepts.
pub fn next_delay(interval_seconds: u32) -> u32 {
    interval_seconds.max(MINIMUM_INTERVAL_SECONDS)
}

/// A `slow_down` never shortens the interval: the server is saying the loop was too eager, and
/// taking the larger of the two stops a flow swinging between cadences.
pub fn slowed(interval_seconds: u32, asked: u32) -> u32 {
    interval_seconds.max(asked)
}

/// Whether the code has outlived its window, counted from when it was issued.
pub fn has_expired(expires_in_seconds: u32, waited_seconds: u64) -> bool {
    waited_seconds >= u64::from(expires_in_seconds)
}

pub const EXPIRED: &str = "The sign-in code expired before it was approved. Start again.";
pub const NO_TOKEN: &str = "Enter an access token.";
pub const CAPABILITIES_UNKNOWN: &str =
    "GitDash could not check whether a browser sign-in is available. Paste an access token instead.";

pub fn signed_in(host: &str, username: &str) -> String {
    format!(
        "Signed in to {host} as {username}. Every repository under this account now authenticates \
         from GitDash."
    )
}

/// Why a host has no browser sign-in, when the issuer serves only github.com.
pub fn browser_only_for_github(host: &str) -> String {
    format!(
        "GitDash can only open a browser sign-in for github.com. Paste an access token for {host} \
         instead."
    )
}

pub fn no_browser_sign_in(host: &str) -> String {
    format!("GitDash cannot open a browser sign-in for {host}. Paste an access token instead.")
}

/// The pages GitDash opens for github.com. Another host's page is not GitDash's to guess, and a
/// wrong guess would send a user to create a token somewhere unintended.
pub fn token_page(host: &str) -> Option<&'static str> {
    is_github(host)
        .then_some("https://github.com/settings/tokens/new?scopes=repo&description=GitDash")
}

/// Device flow needs a client GitHub knows about and there is no dynamic registration, so
/// registering one is the one manual step the browser route cannot avoid.
pub fn registration_page(host: &str) -> Option<&'static str> {
    is_github(host).then_some("https://github.com/settings/applications/new")
}

fn is_github(host: &str) -> bool {
    host.to_lowercase() == "github.com"
}

/// Whether a host offers a browser sign-in, and why not when it cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub device_flow_available: bool,
    pub device_flow_problem: Option<String>,
    /// Public by design, so it is shown and can be edited.
    pub client_registration: Option<String>,
}

/// Where a sign-in has got to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Starting,
    /// Waiting for the user to approve the code on the host's site.
    Waiting {
        user_code: String,
        verification_uri: String,
        expires_in_seconds: u32,
    },
    /// A pasted token is being checked with the host.
    Verifying,
    Done {
        message: String,
    },
    Failed {
        message: String,
    },
}

/// Everything the dialog is drawn from.
pub struct Input<'a> {
    pub host: &'a str,
    /// The account it was opened for, shown so the user knows what it will cover.
    pub owner: Option<&'a str>,
    pub stage: &'a Stage,
    /// `None` while it is still being asked.
    pub capabilities: Option<&'a Capabilities>,
    pub saving_client: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SignInView {
    pub title: String,
    /// False while a code waits for approval, so a stray click does not abandon it.
    pub dismiss_on_backdrop: bool,
    /// Once signed in, this is all the dialog says.
    pub done: Option<String>,
    pub lede: String,
    pub waiting: Option<WaitingView>,
    pub browser: Option<BrowserButton>,
    pub registration: Option<RegistrationView>,
    pub token: Option<TokenView>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WaitingView {
    /// Followed by the address, which opens it.
    pub prompt: String,
    pub verification_uri: String,
    /// Shown on purpose: the user types it on the host's page.
    pub user_code: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BrowserButton {
    pub label: String,
    pub enabled: bool,
}

/// Where the OAuth client identifier that enables the browser route is entered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RegistrationView {
    pub label: String,
    /// The act that opens the registration page, drawn at the start of `note`.
    pub register: String,
    pub note: Phrase,
    pub placeholder: String,
    /// What the field starts with: the identifier already configured.
    pub initial: String,
    pub saving: bool,
    pub save: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TokenView {
    pub label: String,
    /// The act that opens the host's token form, where GitDash knows it.
    pub create: Option<String>,
    pub placeholder: String,
    pub note: Phrase,
    pub verifying: bool,
    pub save: String,
}

impl SignInView {
    pub fn of(input: &Input) -> Self {
        let Input {
            host,
            owner,
            stage,
            capabilities,
            saving_client,
        } = *input;
        let target = match owner {
            Some(owner) => format!("{host}/{owner}"),
            None => host.to_string(),
        };
        let waiting = matches!(stage, Stage::Waiting { .. });
        let device_flow = capabilities.is_some_and(|found| found.device_flow_available);
        let open = !waiting && !matches!(stage, Stage::Done { .. });
        Self {
            title: format!("Sign in to {target}"),
            dismiss_on_backdrop: !waiting,
            done: match stage {
                Stage::Done { message } => Some(message.clone()),
                _ => None,
            },
            lede: "GitDash keeps this credential in its own store, encrypted by your operating \
                   system. It is not written to your Git configuration and does not change what \
                   your terminal uses."
                .to_string(),
            waiting: match stage {
                Stage::Waiting {
                    user_code,
                    verification_uri,
                    expires_in_seconds,
                } => Some(WaitingView {
                    prompt: "Enter this code at".to_string(),
                    verification_uri: verification_uri.clone(),
                    user_code: user_code.clone(),
                    note: format!(
                        "Waiting for approval. This code expires in {} minutes.",
                        rounded_minutes(*expires_in_seconds)
                    ),
                }),
                _ => None,
            },
            browser: (open && device_flow).then(|| {
                let starting = matches!(stage, Stage::Starting);
                BrowserButton {
                    label: if starting {
                        "Opening browser…"
                    } else {
                        "Sign in with GitHub"
                    }
                    .to_string(),
                    enabled: !starting,
                }
            }),
            registration: (open && !device_flow && is_github(host)).then(|| RegistrationView {
                label: "GitHub OAuth client ID — enables the browser sign-in".to_string(),
                register: "Register an application".to_string(),
                note: Phrase::plain("with ").strong("Enable Device Flow").and(
                    " ticked, then paste its Client ID here. Any callback URL will do — device \
                     flow never uses one.",
                ),
                placeholder: "Iv23li… or Iv1.…".to_string(),
                initial: capabilities
                    .and_then(|found| found.client_registration.clone())
                    .unwrap_or_default(),
                saving: saving_client,
                save: if saving_client {
                    "Saving…"
                } else {
                    "Save client ID"
                }
                .to_string(),
            }),
            token: open.then(|| {
                let verifying = matches!(stage, Stage::Verifying);
                TokenView {
                    label: if device_flow {
                        "Or paste an access token"
                    } else {
                        "Paste an access token"
                    }
                    .to_string(),
                    create: token_page(host)
                        .map(|_| "Open github.com to create a token".to_string()),
                    placeholder: "ghp_… or github_pat_…".to_string(),
                    note: Phrase::plain("It needs the ").code("repo").and(format!(
                        " scope to reach private repositories. GitDash checks the token with \
                         {host} and files it under whichever account {host} says it belongs to."
                    )),
                    verifying,
                    save: if verifying {
                        "Checking…"
                    } else {
                        "Save token"
                    }
                    .to_string(),
                }
            }),
            error: match stage {
                Stage::Failed { message } => Some(message.clone()),
                _ => None,
            },
        }
    }
}

/// Minutes as the dialog has always rounded them: halves go up.
fn rounded_minutes(seconds: u32) -> u32 {
    (seconds + 30) / 60
}
