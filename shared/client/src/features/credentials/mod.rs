//! GitDash's own signed-in accounts, and the one sign-in that can be open.
//!
//! The engine owns the store itself — its format, its per-account scoping and its at-rest
//! encryption live in `core/src/git/credentials`, because the process Git invokes as a credential
//! helper is the engine binary. What lives here is what the engine cannot do from inside a helper
//! invocation: obtaining a token in the first place.
//!
//! No secret is ever kept in state or put in a view. A token exists only inside the worker that
//! checks and stores it, and a device code only inside the task that polls with it. The CLI shares
//! the store, so it can change outside this window: an authentication failure reads it again
//! before any heading claims anything.
//!
//! The sign-in is not a dialog of the slot. It opens from a dialog as well as from the list (Sign
//! in from Publish project's account check, for one), and drawn above it, it leaves that dialog as
//! it was. It still counts as the user moving on, so a plan on its way does not land under it.

#[cfg(test)]
mod tests;

use crate::api::patch::PlatformEffect;
use crate::ports::credential_issuer::DevicePoll;
use crate::ports::Ports;
use crate::store::{Ctx, State};
use gitdash_rules::credentials::sign_in::{self, Capabilities, Input, SignInView, Stage};
use gitdash_rules::credentials::{scope_of, CredentialAccount};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Credentials {
    accounts: Vec<CredentialAccount>,
    /// Reads of the store, so that only the newest lands.
    reads: u64,
    accounts_changed: bool,
    sign_in: Option<SignIn>,
    /// Numbers dialogs and attempts, so that an answer meant for an older one is dropped.
    last: u32,
    view_changed: bool,
}

struct SignIn {
    dialog: u32,
    attempt: u32,
    host: String,
    owner: Option<String>,
    capabilities: Option<Capabilities>,
    stage: Stage,
    saving_client: bool,
}

/// A page on the host's site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// Where the code is entered.
    Verification,
    Token,
    Registration,
}

impl Credentials {
    pub(crate) fn signing_in(&self) -> bool {
        self.sign_in.is_some()
    }

    pub(crate) fn accounts(&self) -> &[CredentialAccount] {
        &self.accounts
    }

    pub(crate) fn take_accounts_changed(&mut self) -> bool {
        std::mem::take(&mut self.accounts_changed)
    }

    pub(crate) fn touch(&mut self) {
        self.view_changed = true;
    }

    pub(crate) fn take_view(&mut self) -> Option<Option<SignInView>> {
        std::mem::take(&mut self.view_changed).then(|| {
            self.sign_in.as_ref().map(|open| {
                SignInView::of(&Input {
                    host: &open.host,
                    owner: open.owner.as_deref(),
                    stage: &open.stage,
                    capabilities: open.capabilities.as_ref(),
                    saving_client: open.saving_client,
                })
            })
        })
    }

    fn next(&mut self) -> u32 {
        self.last += 1;
        self.last
    }

    /// The open sign-in, while it is still the one `dialog` names.
    fn open(&mut self, dialog: u32) -> Option<&mut SignIn> {
        self.view_changed = true;
        self.sign_in.as_mut().filter(|open| open.dialog == dialog)
    }

    /// The same, while `attempt` is still its newest.
    fn attempt(&mut self, attempt: u32) -> Option<&mut SignIn> {
        self.view_changed = true;
        self.sign_in.as_mut().filter(|open| open.attempt == attempt)
    }
}

/// Read the store again.
pub(crate) fn refresh(ctx: &Ctx) {
    let read = ctx.update(|state| {
        state.credentials.reads += 1;
        state.credentials.reads
    });
    let ctx = ctx.clone();
    ctx.clone().spawn(async move {
        let listed = ctx.blocking(|ports| ports.credential_store.list()).await;
        let accounts: Vec<CredentialAccount> = match listed {
            Ok(stored) => stored
                .iter()
                .map(|account| CredentialAccount::of(&account.scope, &account.username))
                .collect(),
            // An unreadable store is reported where an operation fails. Reading every account as
            // signed out routes to the sign-in that would fix it either way.
            Err(_) => Vec::new(),
        };
        ctx.update(|state| {
            let credentials = &mut state.credentials;
            if read == credentials.reads && credentials.accounts != accounts {
                credentials.accounts = accounts;
                credentials.accounts_changed = true;
            }
        });
    });
}

/// Open the sign-in for `host/owner`, the spelling a group and a row use.
pub(crate) fn open(ctx: &Ctx, account: &str) {
    let (host, owner) = account.split_once('/').unwrap_or((account, ""));
    let host = host.to_string();
    let dialog = ctx.update(|state| {
        state.dialogs.forget_plans();
        let credentials = &mut state.credentials;
        let dialog = credentials.next();
        credentials.sign_in = Some(SignIn {
            dialog,
            attempt: dialog,
            host: host.clone(),
            owner: (!owner.is_empty()).then(|| owner.to_string()),
            capabilities: None,
            stage: Stage::Idle,
            saving_client: false,
        });
        credentials.view_changed = true;
        dialog
    });
    let ctx = ctx.clone();
    ctx.clone().spawn(async move {
        let found = ctx
            .blocking(move |ports| Ok(capabilities(ports, &host)))
            .await;
        let found = found.unwrap_or_else(|_| Capabilities {
            device_flow_available: false,
            device_flow_problem: Some(sign_in::CAPABILITIES_UNKNOWN.to_string()),
            client_registration: None,
        });
        ctx.update(|state| {
            if let Some(open) = state.credentials.open(dialog) {
                open.capabilities = Some(found);
            }
        });
    });
}

/// Close it. A browser sign-in still waiting is abandoned with it.
pub(crate) fn close(ctx: &Ctx) {
    ctx.update(close_now);
}

pub(crate) fn close_now(state: &mut State) {
    if state.credentials.sign_in.take().is_some() {
        state.dialogs.forget_plans();
        state.credentials.view_changed = true;
    }
}

/// Start the browser route: show a code, open the page it is entered on, and wait for approval.
pub(crate) fn start_browser(ctx: &Ctx) {
    let Some((attempt, host)) = begin(ctx, Stage::Starting) else {
        return;
    };
    ctx.spawn(browser(ctx.clone(), attempt, host));
}

async fn browser(ctx: Ctx, attempt: u32, host: String) {
    let asked = host.clone();
    let started = ctx
        .blocking(move |ports| begin_device_flow(ports, &asked))
        .await;
    let authorization = match started {
        Ok(authorization) => authorization,
        Err(message) => return fail(&ctx, attempt, message),
    };
    let waiting = Stage::Waiting {
        user_code: authorization.user_code.clone(),
        verification_uri: authorization.verification_uri.clone(),
        expires_in_seconds: authorization.expires_in_seconds,
    };
    if !set_stage(&ctx, attempt, waiting) {
        return;
    }
    open_url(&ctx, &authorization.verification_uri);

    // Counted from when the code was issued, whatever happens on screen meanwhile.
    let issued = ctx.elapsed();
    let mut interval = authorization.interval_seconds;
    loop {
        ctx.sleep(Duration::from_secs(sign_in::next_delay(interval).into()))
            .await;
        if !is_current(&ctx, attempt) {
            return;
        }
        let waited = ctx.elapsed().saturating_sub(issued);
        if sign_in::has_expired(authorization.expires_in_seconds, waited.as_secs()) {
            return fail(&ctx, attempt, sign_in::EXPIRED.to_string());
        }
        let (asked, code) = (host.clone(), authorization.device_code.clone());
        let polled = ctx
            .blocking(move |ports| poll_once(ports, &asked, &code))
            .await;
        match polled {
            Ok(Polled::Pending) => {}
            Ok(Polled::SlowDown(asked)) => interval = sign_in::slowed(interval, asked),
            Ok(Polled::Signed(account)) => {
                // Stored whether or not anyone still waits for it, so the list learns either way.
                refresh(&ctx);
                let message = sign_in::signed_in(&account.host, &account.username);
                set_stage(&ctx, attempt, Stage::Done { message });
                return;
            }
            Ok(Polled::Failed(message)) | Err(message) => return fail(&ctx, attempt, message),
        }
    }
}

/// Check a pasted token with its host and store it under the account the host names.
pub(crate) fn save_token(ctx: &Ctx, token: String) {
    let token = token.trim().to_string();
    if token.is_empty() {
        let attempt = ctx.read(|state| state.credentials.sign_in.as_ref().map(|open| open.attempt));
        if let Some(attempt) = attempt {
            fail(ctx, attempt, sign_in::NO_TOKEN.to_string());
        }
        return;
    }
    let Some((attempt, host)) = begin(ctx, Stage::Verifying) else {
        return;
    };
    let ctx = ctx.clone();
    ctx.clone().spawn(async move {
        let asked = host.clone();
        let stored = ctx
            .blocking(move |ports| store_verified(ports, &asked, &token))
            .await;
        match stored {
            Ok(account) => {
                refresh(&ctx);
                let message = sign_in::signed_in(&host, &account.username);
                set_stage(&ctx, attempt, Stage::Done { message });
            }
            Err(message) => fail(&ctx, attempt, message),
        }
    });
}

/// Record the OAuth client that enables the browser route.
pub(crate) fn save_registration(ctx: &Ctx, registration: String) {
    let registration = registration.trim().to_string();
    if registration.is_empty() {
        return;
    }
    let opened = ctx.update(|state| {
        let open = state.credentials.sign_in.as_mut()?;
        open.saving_client = true;
        state.credentials.view_changed = true;
        Some((open.dialog, open.attempt, open.host.clone()))
    });
    let Some((dialog, attempt, host)) = opened else {
        return;
    };
    let ctx = ctx.clone();
    ctx.clone().spawn(async move {
        let saved = ctx
            .blocking(move |ports| {
                let issuer = &ports.credential_issuer;
                issuer.set_client_registration(&host, &registration)?;
                Ok(capabilities(ports, &host))
            })
            .await;
        ctx.update(|state| {
            if let Some(open) = state.credentials.open(dialog) {
                open.saving_client = false;
                match saved {
                    Ok(found) => open.capabilities = Some(found),
                    Err(message) if open.attempt == attempt => {
                        open.stage = Stage::Failed { message };
                    }
                    Err(_) => {}
                }
            }
        });
    });
}

/// Forget one stored credential.
pub(crate) fn sign_out(ctx: &Ctx, scope: String) {
    let ctx = ctx.clone();
    ctx.clone().spawn(async move {
        let forgotten = ctx
            .blocking(move |ports| ports.credential_store.forget(&scope))
            .await;
        if forgotten.is_ok() {
            refresh(&ctx);
        }
    });
}

/// Open one of the host's pages. Only pages GitDash knows are opened, and only over HTTPS.
pub(crate) fn open_page(ctx: &Ctx, page: Page) {
    let address = ctx.read(|state| {
        let open = state.credentials.sign_in.as_ref()?;
        match page {
            Page::Verification => match &open.stage {
                Stage::Waiting {
                    verification_uri, ..
                } => Some(verification_uri.clone()),
                _ => None,
            },
            Page::Token => sign_in::token_page(&open.host).map(str::to_string),
            Page::Registration => sign_in::registration_page(&open.host).map(str::to_string),
        }
    });
    if let Some(address) = address {
        open_url(ctx, &address);
    }
}

/// The verification address comes from the host's answer, and it is the one value in this flow
/// the user is asked to trust with a code, so it must not become a `file:` or custom-scheme target.
fn open_url(ctx: &Ctx, address: &str) {
    if let Ok(url) = url::Url::parse(address) {
        if url.scheme() == "https" {
            ctx.effect(PlatformEffect::OpenUrl { url: url.into() });
        }
    }
}

/// A new attempt in the open sign-in. Whatever an older one was waiting for no longer lands.
fn begin(ctx: &Ctx, stage: Stage) -> Option<(u32, String)> {
    ctx.update(|state| {
        let credentials = &mut state.credentials;
        let attempt = credentials.next();
        let open = credentials.sign_in.as_mut()?;
        open.attempt = attempt;
        open.stage = stage;
        credentials.view_changed = true;
        Some((attempt, open.host.clone()))
    })
}

fn is_current(ctx: &Ctx, attempt: u32) -> bool {
    ctx.read(|state| {
        let open = state.credentials.sign_in.as_ref();
        open.is_some_and(|open| open.attempt == attempt)
    })
}

fn set_stage(ctx: &Ctx, attempt: u32, stage: Stage) -> bool {
    ctx.update(|state| {
        let open = state.credentials.attempt(attempt);
        open.map(|open| open.stage = stage).is_some()
    })
}

fn fail(ctx: &Ctx, attempt: u32, message: String) {
    set_stage(ctx, attempt, Stage::Failed { message });
}

fn capabilities(ports: &Ports, host: &str) -> Capabilities {
    let issuer = &ports.credential_issuer;
    let supported = issuer.supports_host(host);
    let problem = if supported {
        issuer.unavailable_reason(host)
    } else {
        Some(sign_in::browser_only_for_github(host))
    };
    Capabilities {
        device_flow_available: supported && problem.is_none(),
        device_flow_problem: problem,
        client_registration: issuer.client_registration(host),
    }
}

fn begin_device_flow(
    ports: &Ports,
    host: &str,
) -> Result<crate::ports::credential_issuer::DeviceAuthorization, String> {
    let issuer = &ports.credential_issuer;
    if !issuer.supports_host(host) {
        return Err(sign_in::no_browser_sign_in(host));
    }
    if let Some(problem) = issuer.unavailable_reason(host) {
        return Err(problem);
    }
    issuer.start(host)
}

/// One poll, as far as anyone outside the worker learns it: a granted token is stored before the
/// worker returns, and only the account it was filed under comes back.
enum Polled {
    Pending,
    SlowDown(u32),
    Signed(CredentialAccount),
    Failed(String),
}

fn poll_once(ports: &Ports, host: &str, device_code: &str) -> Result<Polled, String> {
    Ok(match ports.credential_issuer.poll(host, device_code)? {
        DevicePoll::Pending => Polled::Pending,
        DevicePoll::SlowDown { interval_seconds } => Polled::SlowDown(interval_seconds),
        DevicePoll::Granted { token } => match store_verified(ports, host, &token) {
            Ok(account) => Polled::Signed(account),
            Err(message) => Polled::Failed(message),
        },
        DevicePoll::Failed { message } => Polled::Failed(message),
    })
}

/// The account a credential is filed under is the one the host confirms, never one the user typed.
fn store_verified(ports: &Ports, host: &str, token: &str) -> Result<CredentialAccount, String> {
    let username = ports.credential_issuer.identify(host, token)?;
    let store = &ports.credential_store;
    store.save("https", host, Some(&username), &username, token)?;
    Ok(CredentialAccount::of(&scope_of(host, &username), &username))
}
