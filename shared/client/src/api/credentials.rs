//! Signing accounts in to GitDash's own credential store, and out again.

use crate::features::credentials::{self, Page};
use crate::store::Ctx;
use serde::Deserialize;
use specta::Type;
use std::fmt;

#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CredentialsIntent {
    /// Opens the sign-in for `host/owner`, or for a whole host.
    SignIn {
        account: String,
    },
    CloseSignIn,
    /// The browser route, for hosts that offer it.
    StartBrowserSignIn,
    /// What the user pasted. It goes no further than the worker that checks and stores it.
    SaveToken {
        token: String,
    },
    SaveClientRegistration {
        registration: String,
    },
    OpenVerificationPage,
    OpenTokenPage,
    OpenRegistrationPage,
    /// By the store key the heading was given.
    SignOut {
        scope: String,
    },
}

impl CredentialsIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::SignIn { account } => credentials::open(ctx, &account),
            Self::CloseSignIn => credentials::close(ctx),
            Self::StartBrowserSignIn => credentials::start_browser(ctx),
            Self::SaveToken { token } => credentials::save_token(ctx, token),
            Self::SaveClientRegistration { registration } => {
                credentials::save_registration(ctx, registration);
            }
            Self::OpenVerificationPage => credentials::open_page(ctx, Page::Verification),
            Self::OpenTokenPage => credentials::open_page(ctx, Page::Token),
            Self::OpenRegistrationPage => credentials::open_page(ctx, Page::Registration),
            Self::SignOut { scope } => credentials::sign_out(ctx, scope),
        }
    }
}

/// Written out by hand so that a token can never reach a log through `{:?}`.
impl fmt::Debug for CredentialsIntent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SaveToken { .. } => f.write_str("SaveToken { token: <hidden> }"),
            Self::SignIn { account } => f.debug_struct("SignIn").field("account", account).finish(),
            Self::CloseSignIn => f.write_str("CloseSignIn"),
            Self::StartBrowserSignIn => f.write_str("StartBrowserSignIn"),
            Self::SaveClientRegistration { registration } => f
                .debug_struct("SaveClientRegistration")
                .field("registration", registration)
                .finish(),
            Self::OpenVerificationPage => f.write_str("OpenVerificationPage"),
            Self::OpenTokenPage => f.write_str("OpenTokenPage"),
            Self::OpenRegistrationPage => f.write_str("OpenRegistrationPage"),
            Self::SignOut { scope } => f.debug_struct("SignOut").field("scope", scope).finish(),
        }
    }
}
