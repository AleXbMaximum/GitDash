//! Stable host contract for creating a hosted repository before the engine attaches and pushes.
//!
//! Outbound boundary for hosted-repository providers.

use gitdash_rules::repository_publishing::{CloneTransport, RepositoryVisibility};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Whether one repository-publishing provider is usable for one host right now.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PublishProviderProbe {
    pub provider: String,
    pub available: bool,
    pub authenticated: bool,
    pub account: Option<String>,
    pub host: String,
    pub problem: Option<String>,
}

/// Everything needed to create a hosted repository without inspecting the local repository.
#[derive(Deserialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateHostedRepositoryRequest {
    pub provider: String,
    pub host: String,
    pub owner: String,
    pub name: String,
    pub description: Option<String>,
    pub visibility: RepositoryVisibility,
    pub transport: CloneTransport,
}

/// Hosted identity and URLs verified safe for the subsequent attach-and-publish use case.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostedRepositoryReceipt {
    pub provider: String,
    pub repository_id: String,
    pub host: String,
    pub owner: String,
    pub name: String,
    pub web_url: String,
    pub ssh_url: String,
    pub https_url: String,
    pub remote_url: String,
    pub visibility: RepositoryVisibility,
}

/// The mutation-aware result of one hosted-repository creation request.
///
/// Callers may retry only `NotCreated`. The remaining non-success outcomes deliberately keep
/// creation and attachment separate: neither may be treated as permission to create again or to
/// hand an unverified URL to the engine.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HostedRepositoryCreationOutcome {
    Created {
        receipt: HostedRepositoryReceipt,
    },
    NotCreated {
        message: String,
    },
    OutcomeUnknown {
        message: String,
        web_url: Option<String>,
    },
    CreatedButNotAttachable {
        message: String,
        web_url: Option<String>,
    },
}

pub trait RepositoryPublishingProvider: Send + Sync {
    fn provider_id(&self) -> &'static str;

    fn probe(&self, host: &str) -> PublishProviderProbe;

    fn create_hosted_repository(
        &self,
        request: &CreateHostedRepositoryRequest,
    ) -> HostedRepositoryCreationOutcome;
}

pub type SharedRepositoryPublishingProvider = Arc<dyn RepositoryPublishingProvider>;

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt() -> HostedRepositoryReceipt {
        HostedRepositoryReceipt {
            provider: "fixture".into(),
            repository_id: "1".into(),
            host: "forge.example".into(),
            owner: "owner".into(),
            name: "name".into(),
            web_url: "https://forge.example/owner/name".into(),
            ssh_url: "git@forge.example:owner/name.git".into(),
            https_url: "https://forge.example/owner/name.git".into(),
            remote_url: "git@forge.example:owner/name.git".into(),
            visibility: RepositoryVisibility::Private,
        }
    }

    #[test]
    fn every_creation_outcome_has_a_stable_discriminant() {
        let outcomes = [
            (
                HostedRepositoryCreationOutcome::Created { receipt: receipt() },
                "created",
            ),
            (
                HostedRepositoryCreationOutcome::NotCreated {
                    message: "not created".into(),
                },
                "notCreated",
            ),
            (
                HostedRepositoryCreationOutcome::OutcomeUnknown {
                    message: "unknown".into(),
                    web_url: None,
                },
                "outcomeUnknown",
            ),
            (
                HostedRepositoryCreationOutcome::CreatedButNotAttachable {
                    message: "not attachable".into(),
                    web_url: None,
                },
                "createdButNotAttachable",
            ),
        ];

        for (outcome, expected_kind) in outcomes {
            let value = serde_json::to_value(outcome).unwrap();
            assert_eq!(value["kind"], expected_kind);
        }
    }
}
