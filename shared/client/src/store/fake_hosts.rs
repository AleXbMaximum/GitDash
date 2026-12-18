//! A credential store, a sign-in issuer and a publishing provider that answer what a test says.
//!
//! Every value here is made up. Each answer waits for [`super::testing::Rig::work`] like any other
//! port call, so a test can close a dialog while one is on its way.

use crate::ports::credential_issuer::{DeviceAuthorization, DevicePoll, HostCredentialIssuer};
use crate::ports::credential_store::{CredentialStore, StoredAccount};
use crate::ports::repository_publishing::{
    CreateHostedRepositoryRequest, HostedRepositoryCreationOutcome, HostedRepositoryReceipt,
    PublishProviderProbe, RepositoryPublishingProvider,
};
use gitdash_rules::repository_publishing::RepositoryVisibility;
use std::collections::VecDeque;
use std::sync::Mutex;

/// Shaped like nothing a real host issues.
pub(crate) const DEVICE_CODE: &str = "device-code-for-tests";
pub(crate) const GRANTED: &str = "granted-secret-for-tests";

pub(crate) struct FakeHosts {
    pub(crate) accounts: Mutex<Result<Vec<StoredAccount>, String>>,
    /// What was stored, as (owner, secret).
    pub(crate) saved: Mutex<Vec<(String, String)>>,
    pub(crate) forgotten: Mutex<Vec<String>>,
    pub(crate) polls: Mutex<VecDeque<Result<DevicePoll, String>>>,
    /// Every device code a poll was given.
    pub(crate) polled_with: Mutex<Vec<String>>,
    pub(crate) identity: Mutex<Result<String, String>>,
    pub(crate) registration: Mutex<Option<String>>,
    pub(crate) probe: Mutex<PublishProviderProbe>,
    pub(crate) outcomes: Mutex<VecDeque<HostedRepositoryCreationOutcome>>,
    pub(crate) created: Mutex<Vec<CreateHostedRepositoryRequest>>,
}

impl Default for FakeHosts {
    fn default() -> Self {
        Self {
            accounts: Mutex::new(Ok(Vec::new())),
            saved: Mutex::default(),
            forgotten: Mutex::default(),
            polls: Mutex::default(),
            polled_with: Mutex::default(),
            identity: Mutex::new(Ok("Ada".to_string())),
            registration: Mutex::new(Some("client-for-tests".to_string())),
            probe: Mutex::new(PublishProviderProbe {
                provider: "github".to_string(),
                available: true,
                authenticated: true,
                account: Some("ada".to_string()),
                host: "github.com".to_string(),
                problem: None,
            }),
            outcomes: Mutex::default(),
            created: Mutex::default(),
        }
    }
}

impl FakeHosts {
    pub(crate) fn hosted(owner: &str, name: &str) -> HostedRepositoryReceipt {
        HostedRepositoryReceipt {
            provider: "github".to_string(),
            repository_id: "1".to_string(),
            host: "github.com".to_string(),
            owner: owner.to_string(),
            name: name.to_string(),
            web_url: format!("https://github.com/{owner}/{name}"),
            ssh_url: format!("git@github.com:{owner}/{name}.git"),
            https_url: format!("https://github.com/{owner}/{name}.git"),
            remote_url: format!("git@github.com:{owner}/{name}.git"),
            visibility: RepositoryVisibility::Private,
        }
    }
}

impl CredentialStore for FakeHosts {
    fn list(&self) -> Result<Vec<StoredAccount>, String> {
        self.accounts.lock().unwrap().clone()
    }

    fn save(
        &self,
        _protocol: &str,
        host: &str,
        owner: Option<&str>,
        username: &str,
        secret: &str,
    ) -> Result<(), String> {
        let owner = owner.unwrap_or_default().to_string();
        self.saved
            .lock()
            .unwrap()
            .push((owner.clone(), secret.to_string()));
        if let Ok(accounts) = self.accounts.lock().unwrap().as_mut() {
            accounts.push(StoredAccount {
                scope: format!("https://{}/{}", host.to_lowercase(), owner.to_lowercase()),
                username: username.to_string(),
            });
        }
        Ok(())
    }

    fn forget(&self, scope: &str) -> Result<(), String> {
        self.forgotten.lock().unwrap().push(scope.to_string());
        if let Ok(accounts) = self.accounts.lock().unwrap().as_mut() {
            accounts.retain(|account| account.scope != scope);
        }
        Ok(())
    }
}

impl HostCredentialIssuer for FakeHosts {
    fn supports_host(&self, host: &str) -> bool {
        host == "github.com"
    }

    fn unavailable_reason(&self, _host: &str) -> Option<String> {
        self.registration
            .lock()
            .unwrap()
            .is_none()
            .then(|| "No OAuth client is registered.".to_string())
    }

    fn start(&self, _host: &str) -> Result<DeviceAuthorization, String> {
        Ok(DeviceAuthorization {
            device_code: DEVICE_CODE.to_string(),
            user_code: "WXYZ-0000".to_string(),
            verification_uri: "https://github.com/login/device".to_string(),
            expires_in_seconds: 60,
            interval_seconds: 5,
        })
    }

    fn poll(&self, _host: &str, device_code: &str) -> Result<DevicePoll, String> {
        self.polled_with
            .lock()
            .unwrap()
            .push(device_code.to_string());
        let next = self.polls.lock().unwrap().pop_front();
        next.unwrap_or(Ok(DevicePoll::Pending))
    }

    fn identify(&self, _host: &str, _token: &str) -> Result<String, String> {
        self.identity.lock().unwrap().clone()
    }

    fn client_registration(&self, _host: &str) -> Option<String> {
        self.registration.lock().unwrap().clone()
    }

    fn set_client_registration(&self, _host: &str, registration: &str) -> Result<(), String> {
        *self.registration.lock().unwrap() = Some(registration.to_string());
        Ok(())
    }
}

impl RepositoryPublishingProvider for FakeHosts {
    fn provider_id(&self) -> &'static str {
        "github"
    }

    fn probe(&self, host: &str) -> PublishProviderProbe {
        let probe = self.probe.lock().unwrap().clone();
        PublishProviderProbe {
            host: host.to_string(),
            ..probe
        }
    }

    fn create_hosted_repository(
        &self,
        request: &CreateHostedRepositoryRequest,
    ) -> HostedRepositoryCreationOutcome {
        self.created.lock().unwrap().push(request.clone());
        let next = self.outcomes.lock().unwrap().pop_front();
        next.unwrap_or_else(|| HostedRepositoryCreationOutcome::Created {
            receipt: Self::hosted(&request.owner, &request.name),
        })
    }
}
