//! GitHub's OAuth device flow, plus the identity check every stored token goes through.
//!
//! Device flow is the right shape for a desktop app: the token is minted by GitHub, arrives
//! over the host's own HTTPS connection, and never passes through the WebView or a text field.
//! The user reads a short code and types it into a page they navigated to themselves, which is
//! also what makes it phishing-resistant — GitDash never asks for a password.
//!
//! ## The client identifier
//!
//! Device flow requires an OAuth application registered with GitHub; there is no generic
//! identifier and no dynamic registration, and borrowing another product's would tie GitDash's
//! sign-ins to a client it does not control and can have revoked.
//!
//! So the identifier is configuration, settable in the sign-in dialog and read on every call.
//! Requiring a rebuild to change it would mean nobody could use browser sign-in without a
//! toolchain. A build-time `GITDASH_GITHUB_CLIENT_ID` remains as a default for packaged
//! builds; the runtime value wins. Until either exists this adapter reports the browser
//! sign-in unavailable rather than failing when the user presses the button, and token entry
//! never depends on it.

use gitdash_client::ports::credential_issuer::{
    DeviceAuthorization, DevicePoll, HostCredentialIssuer,
};
use gitdash_client::ports::storage::SharedStorage;
use std::time::Duration;

const HOST: &str = "github.com";
const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const ACCESS_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const IDENTITY_URL: &str = "https://api.github.com/user";

/// `repo` is what makes a private repository fetchable, which is the whole point of signing
/// in; the rest of GitDash's remote work is covered by it.
const SCOPE: &str = "repo";

/// A client identifier baked in at build time, used only when nothing has been configured at
/// runtime. Packaged builds can ship one; a build without it is fully usable once the user
/// registers their own application and saves the identifier in the sign-in dialog.
const BUILT_IN_CLIENT_ID: Option<&str> = option_env!("GITDASH_GITHUB_CLIENT_ID");

/// Where the runtime identifier lives. Ordinary configuration, not the credential store: a
/// client identifier is public by design and protects nothing.
const CLIENT_BLOB: &str = "github-oauth-client";

/// Device-flow calls are short request/response exchanges against a well-known host, so a
/// generous-but-finite deadline is right: long enough that a slow network still completes,
/// short enough that a hung poll does not leave a dialog spinning forever.
const TIMEOUT: Duration = Duration::from_secs(30);

/// GitHub requires a User-Agent and rejects requests without one.
const USER_AGENT: &str = "GitDash";

pub struct GitHubDeviceFlow {
    storage: SharedStorage,
}

impl GitHubDeviceFlow {
    pub fn new(storage: SharedStorage) -> Self {
        Self { storage }
    }

    /// Read on every call rather than cached, so saving an identifier takes effect on the next
    /// press of the button instead of the next launch.
    fn configured_client_id(&self) -> Option<String> {
        let stored = self.storage.load_blob(CLIENT_BLOB.to_string());
        let stored = stored.trim();
        if !stored.is_empty() {
            return Some(stored.to_string());
        }
        BUILT_IN_CLIENT_ID
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
    }

    fn client_id(&self) -> Result<String, String> {
        self.configured_client_id().ok_or_else(|| {
            "GitDash has no GitHub OAuth client identifier yet, so it cannot run a browser \
             sign-in. Register an application with device flow enabled and save its client ID \
             below, or create a token on github.com instead."
                .to_string()
        })
    }

    fn client() -> Result<reqwest::blocking::Client, String> {
        reqwest::blocking::Client::builder()
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| format!("Couldn't prepare the connection to GitHub: {error}"))
    }
}

/// Encode one form body by hand.
///
/// `reqwest`'s own `.form()` and `.json()` sit behind features this crate does not enable, and
/// the bodies here are three short pairs. Turning on `urlencoded` and `json` crate-wide to
/// avoid twenty lines would widen the dependency surface for every other caller too.
fn form_body(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Percent-encode a form value, keeping only the unreserved set of RFC 3986.
///
/// `grant_type` is the one that makes this non-optional: its value contains colons, and a
/// device code is server-chosen text this code should not assume anything about.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(*byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// Read a response body as JSON without the `json` feature.
fn read_json(response: reqwest::blocking::Response, what: &str) -> Result<serde_json::Value, String> {
    let body = response
        .text()
        .map_err(|error| format!("GitHub's {what} response could not be read: {error}"))?;
    serde_json::from_str(&body)
        .map_err(|error| format!("GitHub's {what} response was not valid JSON: {error}"))
}

impl HostCredentialIssuer for GitHubDeviceFlow {
    fn supports_host(&self, host: &str) -> bool {
        host.eq_ignore_ascii_case(HOST)
    }

    fn unavailable_reason(&self, host: &str) -> Option<String> {
        if !self.supports_host(host) {
            return Some(format!("GitDash has no browser sign-in for {host}."));
        }
        self.client_id().err()
    }

    fn start(&self, host: &str) -> Result<DeviceAuthorization, String> {
        let client_id = self.client_id()?;
        if !self.supports_host(host) {
            return Err(format!("GitDash has no browser sign-in for {host}."));
        }
        let response = Self::client()?
            .post(DEVICE_CODE_URL)
            .header("Accept", "application/json")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body(&[("client_id", client_id.as_str()), ("scope", SCOPE)]))
            .send()
            .map_err(|error| format!("Couldn't reach GitHub to start sign-in: {error}"))?;

        let body = read_json(response, "sign-in")?;
        if let Some(error) = github_error(&body) {
            return Err(error);
        }

        let text = |key: &str| body.get(key).and_then(|value| value.as_str());
        Ok(DeviceAuthorization {
            device_code: text("device_code")
                .ok_or("GitHub did not return a device code.")?
                .to_string(),
            user_code: text("user_code")
                .ok_or("GitHub did not return a user code.")?
                .to_string(),
            verification_uri: text("verification_uri")
                .unwrap_or("https://github.com/login/device")
                .to_string(),
            expires_in_seconds: body
                .get("expires_in")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(900) as u32,
            // Never below GitHub's documented floor: polling faster earns a `slow_down` and
            // lengthens the interval for the rest of the flow.
            interval_seconds: body
                .get("interval")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(5)
                .max(5) as u32,
        })
    }

    fn poll(&self, _host: &str, device_code: &str) -> Result<DevicePoll, String> {
        let client_id = self.client_id()?;
        let response = Self::client()?
            .post(ACCESS_TOKEN_URL)
            .header("Accept", "application/json")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body(&[
                ("client_id", client_id.as_str()),
                ("device_code", device_code),
                (
                    "grant_type",
                    "urn:ietf:params:oauth:grant-type:device_code",
                ),
            ]))
            .send()
            .map_err(|error| format!("Couldn't reach GitHub while waiting for approval: {error}"))?;

        let body = read_json(response, "approval")?;

        if let Some(token) = body.get("access_token").and_then(serde_json::Value::as_str) {
            return Ok(DevicePoll::Granted {
                token: token.to_string(),
            });
        }

        Ok(match body.get("error").and_then(serde_json::Value::as_str) {
            // Nobody has approved it yet; this is the normal state for most of the flow.
            Some("authorization_pending") => DevicePoll::Pending,
            Some("slow_down") => DevicePoll::SlowDown {
                interval_seconds: body
                    .get("interval")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(10)
                    .max(5) as u32,
            },
            Some("expired_token") => DevicePoll::Failed {
                message: "The sign-in code expired before it was approved. Start again.".into(),
            },
            Some("access_denied") => DevicePoll::Failed {
                message: "The sign-in was declined on GitHub.".into(),
            },
            Some(other) => DevicePoll::Failed {
                message: github_error(&body)
                    .unwrap_or_else(|| format!("GitHub refused the sign-in: {other}")),
            },
            None => DevicePoll::Failed {
                message: "GitHub returned neither a token nor a reason.".into(),
            },
        })
    }

    fn client_registration(&self, host: &str) -> Option<String> {
        if !self.supports_host(host) {
            return None;
        }
        self.configured_client_id()
    }

    fn set_client_registration(&self, host: &str, registration: &str) -> Result<(), String> {
        if !self.supports_host(host) {
            return Err(format!(
                "GitDash has no browser sign-in for {host}, so a client ID would go unused."
            ));
        }
        let registration = registration.trim();
        // A client identifier is a bare token in GitHub's own alphabet. Refusing anything else
        // catches the common paste mistakes — the whole settings URL, or the client *secret*,
        // which must never be typed into a desktop application at all.
        if !registration.is_empty()
            && !registration
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '.')
        {
            return Err(
                "That does not look like a GitHub client ID. Copy the value labelled Client ID \
                 — not the client secret, and not the page address."
                    .into(),
            );
        }
        self.storage
            .save_blob(CLIENT_BLOB.to_string(), registration.to_string())
    }

    fn identify(&self, host: &str, token: &str) -> Result<String, String> {
        if !self.supports_host(host) {
            return Err(format!(
                "GitDash can only verify tokens against github.com, not {host}."
            ));
        }
        let response = Self::client()?
            .get(IDENTITY_URL)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(token)
            .send()
            .map_err(|error| format!("Couldn't reach GitHub to check the token: {error}"))?;

        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(
                "GitHub rejected that token. Check it was copied whole and has not expired."
                    .into(),
            );
        }
        if !status.is_success() {
            return Err(format!("GitHub refused the token check ({status})."));
        }

        let body = read_json(response, "account")?;
        body.get("login")
            .and_then(serde_json::Value::as_str)
            .filter(|login| !login.trim().is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| "GitHub did not say which account that token belongs to.".into())
    }
}

/// GitHub reports failures in the body with a 200, so the status alone decides nothing.
fn github_error(body: &serde_json::Value) -> Option<String> {
    let code = body.get("error").and_then(serde_json::Value::as_str)?;
    let description = body
        .get("error_description")
        .and_then(serde_json::Value::as_str);
    Some(match description {
        Some(description) => format!("GitHub refused the request: {description}"),
        None => format!("GitHub refused the request: {code}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitdash_client::ports::storage::StoragePort;
    use std::sync::{Arc, Mutex};

    /// Storage that keeps blobs in memory, so the client-identifier rules can be exercised
    /// without touching a real configuration directory.
    #[derive(Default)]
    struct MemoryStorage(Mutex<String>);

    impl StoragePort for MemoryStorage {
        fn read_settings(&self) -> Result<Option<String>, String> {
            Ok(None)
        }
        fn write_settings(&self, _text: &str) -> Result<(), String> {
            Ok(())
        }
        fn keep_settings(&self, _label: &str) -> Result<String, String> {
            Ok(String::new())
        }
        fn load_blob(&self, _name: String) -> String {
            self.0.lock().unwrap().clone()
        }
        fn save_blob(&self, _name: String, value: String) -> Result<(), String> {
            *self.0.lock().unwrap() = value;
            Ok(())
        }
    }

    fn flow() -> GitHubDeviceFlow {
        GitHubDeviceFlow::new(Arc::new(MemoryStorage::default()))
    }

    /// A lookalike host must not be treated as GitHub, and a host this adapter cannot serve
    /// has to be reported before any token is sent anywhere.
    #[test]
    fn only_github_is_claimed() {
        let flow = flow();
        assert!(flow.supports_host("GitHub.com"));
        assert!(!flow.supports_host("github.com.evil.test"));
        assert!(flow.unavailable_reason("gitlab.com").is_some());
        assert!(flow.identify("gitlab.com", "token").is_err());
    }

    /// Saving a client ID must switch the browser sign-in on without a restart, and must
    /// refuse the two pastes that would otherwise fail much later and confusingly: the whole
    /// settings URL, and the client *secret*, which belongs in no desktop application.
    #[test]
    fn a_saved_client_id_enables_the_browser_sign_in_and_obvious_mistakes_are_refused() {
        let flow = flow();
        assert!(flow.unavailable_reason(HOST).is_some());

        flow.set_client_registration(HOST, "Iv23liABCDEF123456").unwrap();
        assert_eq!(
            flow.client_registration(HOST).as_deref(),
            Some("Iv23liABCDEF123456")
        );
        assert!(
            flow.unavailable_reason(HOST).is_none(),
            "the identifier is read back on the next call, not cached from construction"
        );

        for mistake in [
            "https://github.com/settings/applications/12345",
            "ghs_secret_looking_value_with_underscores",
        ] {
            assert!(flow.set_client_registration(HOST, mistake).is_err(), "{mistake}");
        }
        // A refused paste must not have overwritten the working value.
        assert_eq!(
            flow.client_registration(HOST).as_deref(),
            Some("Iv23liABCDEF123456")
        );
    }
}
