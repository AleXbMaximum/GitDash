//! Outbound boundary for obtaining a token.
//!
//! Separate from `credential_store`, because they fail for unrelated reasons and are
//! implemented by unrelated things: the store is the engine binary, and the token source is a
//! network endpoint. Keeping them apart is what lets the service test sign-in without a process
//! and storage without a server.

use std::sync::Arc;

/// What an OAuth device authorization returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceAuthorization {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in_seconds: u32,
    pub interval_seconds: u32,
}

/// One poll of a pending device authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevicePoll {
    Pending,
    SlowDown {
        interval_seconds: u32,
    },
    /// Authorized. The token is returned here and goes straight to the store.
    Granted {
        token: String,
    },
    /// Terminal: expired, denied, or a server error that retrying cannot fix.
    Failed {
        message: String,
    },
}

/// The host that mints and vouches for credentials: it can issue a token through a browser
/// sign-in, and it can say which account any token belongs to.
pub trait HostCredentialIssuer: Send + Sync {
    fn supports_host(&self, host: &str) -> bool;

    /// Why a browser sign-in is unavailable for this host in this build, if it is.
    fn unavailable_reason(&self, host: &str) -> Option<String>;

    fn start(&self, host: &str) -> Result<DeviceAuthorization, String>;

    fn poll(&self, host: &str, device_code: &str) -> Result<DevicePoll, String>;

    /// Confirm a token works and report the account it belongs to.
    ///
    /// This is not part of the browser sign-in: a pasted token needs the same check, which is
    /// why it belongs to the issuer rather than to the device flow alone.
    ///
    /// This is what makes a stored credential trustworthy: the username is whatever the host
    /// says the token is, not whatever the user typed next to it. A credential filed under the
    /// wrong owner is one the helper would refuse to hand back.
    fn identify(&self, host: &str, token: &str) -> Result<String, String>;

    /// The identifier this application is registered as with the host, when its browser
    /// sign-in needs one.
    ///
    /// Not a secret — an OAuth client identifier is public by design, which is why it crosses
    /// to the interface and is stored in ordinary configuration rather than the credential
    /// store. It is settable at runtime because the alternative is asking every user who
    /// registers an application to rebuild GitDash.
    fn client_registration(&self, host: &str) -> Option<String>;

    fn set_client_registration(&self, host: &str, registration: &str) -> Result<(), String>;
}

pub type SharedHostCredentialIssuer = Arc<dyn HostCredentialIssuer>;
