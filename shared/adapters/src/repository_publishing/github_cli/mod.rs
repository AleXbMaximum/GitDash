//! GitHub repository creation through the user's existing `gh` authentication.
//!
//! This adapter owns hosted-repository operations only. It never receives a local path,
//! never starts Git, and deliberately omits every `gh repo create` option that can inspect,
//! clone, attach, or push a local repository.

use crate::github_cli::{
    run as run_process, CredentialSource, Output as GhOutput, RunFailure as GhRunFailure,
};
use gitdash_client::ports::repository_publishing::RepositoryPublishingProvider;
use gitdash_client::ports::repository_publishing::{
    CreateHostedRepositoryRequest, HostedRepositoryCreationOutcome, HostedRepositoryReceipt,
    PublishProviderProbe,
};
use gitdash_rules::repository_publishing::{CloneTransport, RepositoryVisibility};
use serde::Deserialize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const PROVIDER_ID: &str = "github";
const GH_EXECUTABLE: &str = "gh";
const GH_CALL_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone)]
pub struct GitHubCliPublisher {
    runner: Arc<dyn GhRunner>,
}

impl Default for GitHubCliPublisher {
    fn default() -> Self {
        Self {
            runner: Arc::new(ProcessGhRunner),
        }
    }
}

impl GitHubCliPublisher {
    #[cfg(test)]
    fn with_runner(runner: Arc<dyn GhRunner>) -> Self {
        Self { runner }
    }

    fn probe_normalized(&self, host: String) -> PublishProviderProbe {
        let base = || PublishProviderProbe {
            provider: PROVIDER_ID.into(),
            available: false,
            authenticated: false,
            account: None,
            host: host.clone(),
            problem: None,
        };

        let version_args = vec!["--version".to_string()];
        match self.runner.invoke(&host, &version_args) {
            Ok(output) if output.success => {}
            Ok(output) => {
                let mut probe = base();
                probe.available = true;
                probe.problem = Some(format!(
                    "GitHub CLI is installed but its version check failed{}. Reinstall or update `gh`, then try again.",
                    exit_suffix(output.code)
                ));
                return probe;
            }
            Err(failure) => {
                let mut probe = base();
                probe.available = failure.proves_executable_started();
                probe.problem = Some(probe_failure_message(failure));
                return probe;
            }
        }

        let user_args = vec!["api".to_string(), "user".to_string()];
        let user = match self.runner.invoke(&host, &user_args) {
            Ok(output) if output.success => output,
            Ok(output) => {
                let mut probe = base();
                probe.available = true;
                probe.problem = Some(format!(
                    "GitHub CLI is not authenticated for {host}{}. Run `gh auth login --hostname {host}` and try again.",
                    exit_suffix(output.code)
                ));
                return probe;
            }
            Err(failure) => {
                let mut probe = base();
                probe.available = failure.proves_executable_started();
                probe.problem = Some(match failure {
                    GhRunFailure::TimedOut => format!(
                        "GitHub CLI timed out while checking the active account on {host}. Check the network and run `gh auth status --hostname {host}`."
                    ),
                    other => probe_failure_message(other),
                });
                return probe;
            }
        };

        let account = serde_json::from_str::<GitHubUser>(&user.stdout)
            .ok()
            .map(|entry| entry.login.trim().to_string())
            .filter(|login| !login.is_empty());
        let Some(account) = account else {
            let mut probe = base();
            probe.available = true;
            probe.problem = Some(format!(
                "GitHub CLI returned an unreadable active-account response for {host}. Update `gh` and run `gh auth status --hostname {host}`."
            ));
            return probe;
        };

        PublishProviderProbe {
            provider: PROVIDER_ID.into(),
            available: true,
            authenticated: true,
            account: Some(account),
            host,
            problem: None,
        }
    }

    fn create_and_verify(
        &self,
        request: &CreateHostedRepositoryRequest,
        host: String,
        requested_owner: String,
        name: String,
    ) -> HostedRepositoryCreationOutcome {
        let probe = self.probe_normalized(host.clone());
        if !probe.authenticated {
            return not_created(probe.problem.unwrap_or_else(|| {
                format!(
                    "GitHub CLI is not ready for {host}. Run `gh auth status --hostname {host}` and try again."
                )
            }));
        }

        let owner = match self.resolve_owner(&host, &requested_owner) {
            Ok(owner) => owner,
            Err(message) => return not_created(message),
        };
        let repository = format!("{owner}/{name}");
        let mut args = vec!["repo".into(), "create".into(), repository.clone()];
        match request.visibility {
            RepositoryVisibility::Public => args.push("--public".into()),
            RepositoryVisibility::Private => args.push("--private".into()),
            RepositoryVisibility::Internal => {
                return not_created(
                    "The GitHub CLI publisher does not create internal repositories. Choose public or private visibility and try again."
                        .to_owned(),
                );
            }
        }
        if let Some(description) = request
            .description
            .as_deref()
            .map(str::trim)
            .filter(|description| !description.is_empty())
        {
            args.push("--description".into());
            args.push(description.into());
        }

        match self.runner.invoke(&host, &args) {
            Ok(output) if output.success => {}
            Ok(output) => {
                return outcome_unknown(
                    &host,
                    &repository,
                    format!(
                        "GitHub CLI reported that it could not create {repository} on {host}{}, but the process started and GitDash cannot prove that no repository was created. Inspect the exact target before retrying.",
                        exit_suffix(output.code)
                    ),
                );
            }
            Err(failure @ (GhRunFailure::Missing | GhRunFailure::Start)) => {
                return not_created(format!(
                    "GitHub CLI could not start repository creation for {repository} on {host}: {}",
                    run_failure_action(failure)
                ));
            }
            Err(failure @ (GhRunFailure::TimedOut | GhRunFailure::Wait | GhRunFailure::Output)) => {
                return outcome_unknown(
                    &host,
                    &repository,
                    match failure {
                        GhRunFailure::TimedOut => format!(
                            "GitHub CLI timed out while creating {repository} on {host}. The repository may have been created; inspect the exact target before retrying so a name collision is not mistaken for a failed create."
                        ),
                        other => format!(
                            "GitHub CLI started creating {repository} on {host}, but the final outcome is unknown: {} Inspect the exact target before retrying.",
                            run_failure_action(other)
                        ),
                    },
                );
            }
        }

        self.read_back(request, host, owner, name)
    }

    fn resolve_owner(&self, host: &str, requested_owner: &str) -> Result<String, String> {
        let args = vec!["api".into(), format!("users/{requested_owner}")];
        let response = match self.runner.invoke(host, &args) {
            Ok(response) => response,
            Err(failure) => {
                return Err(format!(
                    "GitDash could not verify the GitHub owner `{requested_owner}` on {host} before repository creation: {} No repository creation was attempted.",
                    precreation_failure_action(failure)
                ))
            }
        };
        if !response.success {
            return Err(format!(
                "GitHub did not confirm the owner `{requested_owner}` on {host}{}. Verify the account or organization name and your access, then try again. No repository creation was attempted.",
                exit_suffix(response.code)
            ));
        }

        let returned_owner = serde_json::from_str::<GitHubUser>(&response.stdout)
            .ok()
            .map(|owner| owner.login.trim().to_string())
            .filter(|owner| !owner.is_empty());
        let Some(returned_owner) = returned_owner else {
            return Err(format!(
                "GitHub returned an unreadable identity for owner `{requested_owner}` on {host}. Update `gh` and try again. No repository creation was attempted."
            ));
        };
        if !returned_owner.eq_ignore_ascii_case(requested_owner) {
            return Err(format!(
                "GitHub resolved owner `{requested_owner}` to a different identity on {host}. Verify the exact account or organization name and try again. No repository creation was attempted."
            ));
        }

        Ok(returned_owner)
    }

    fn read_back(
        &self,
        request: &CreateHostedRepositoryRequest,
        host: String,
        requested_owner: String,
        requested_name: String,
    ) -> HostedRepositoryCreationOutcome {
        let repository = format!("{requested_owner}/{requested_name}");
        let repository_endpoint = format!("repos/{repository}");
        let repository_args = vec!["api".into(), repository_endpoint];
        let response = match self.runner.invoke(&host, &repository_args) {
            Ok(response) => response,
            Err(failure) => {
                return created_but_not_attachable(
                    &host,
                    &repository,
                    format!(
                        "GitHub created {repository} on {host}, but GitDash could not verify it: {} Inspect the hosted repository before attaching it or retrying.",
                        run_failure_action(failure)
                    ),
                )
            }
        };
        if !response.success {
            return created_but_not_attachable(
                &host,
                &repository,
                format!(
                    "GitHub created {repository} on {host}, but its identity could not be read back{}. Inspect the hosted repository before retrying.",
                    exit_suffix(response.code)
                ),
            );
        }
        let repository_data: GitHubRepository = match serde_json::from_str(&response.stdout) {
            Ok(repository_data) => repository_data,
            Err(_) => {
                return created_but_not_attachable(
                    &host,
                    &repository,
                    format!(
                        "GitHub created {repository} on {host}, but `gh api` returned an unreadable repository response. Update `gh` and inspect the hosted repository before retrying."
                    ),
                )
            }
        };

        if let Err(message) = verify_identity(
            &repository_data,
            &host,
            &requested_owner,
            &requested_name,
            request.visibility,
        ) {
            return created_but_not_attachable(&host, &repository, message);
        }

        let branches_endpoint = format!("repos/{repository}/branches");
        let branches_args = vec!["api".into(), branches_endpoint];
        let branches = match self.runner.invoke(&host, &branches_args) {
            Ok(branches) => branches,
            Err(failure) => {
                return created_but_not_attachable(
                    &host,
                    &repository,
                    format!(
                        "GitHub created {repository} on {host}, but GitDash could not verify its branches: {} Inspect the hosted repository before attaching it or retrying.",
                        run_failure_action(failure)
                    ),
                )
            }
        };
        if !branches.success {
            return created_but_not_attachable(
                &host,
                &repository,
                format!(
                    "GitHub created {repository} on {host}, but its branches could not be checked{}. Inspect the hosted repository before attaching it.",
                    exit_suffix(branches.code)
                ),
            );
        }
        let branches: Vec<serde_json::Value> = match serde_json::from_str(&branches.stdout) {
            Ok(branches) => branches,
            Err(_) => {
                return created_but_not_attachable(
                    &host,
                    &repository,
                    format!(
                        "GitHub created {repository} on {host}, but `gh api` returned an unreadable branch response. Inspect the hosted repository before attaching it."
                    ),
                )
            }
        };
        if repository_data.size != 0 || !branches.is_empty() {
            return created_but_not_attachable(
                &host,
                &repository,
                format!(
                    "GitHub created {repository} on {host}, but it is not empty. GitDash will not attach or publish to a remote that already contains repository data. Inspect the hosted repository and choose a different empty target."
                ),
            );
        }

        let remote_url = match request.transport {
            CloneTransport::Ssh => repository_data.ssh_url.clone(),
            CloneTransport::Https => repository_data.clone_url.clone(),
        };
        HostedRepositoryCreationOutcome::Created {
            receipt: HostedRepositoryReceipt {
                provider: PROVIDER_ID.into(),
                repository_id: repository_data.id.to_string(),
                host,
                owner: repository_data.owner.login,
                name: repository_data.name,
                web_url: repository_data.html_url,
                ssh_url: repository_data.ssh_url,
                https_url: repository_data.clone_url,
                remote_url,
                visibility: request.visibility,
            },
        }
    }
}

impl RepositoryPublishingProvider for GitHubCliPublisher {
    fn provider_id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn probe(&self, host: &str) -> PublishProviderProbe {
        match normalize_host(host) {
            Ok(host) => self.probe_normalized(host),
            Err(problem) => PublishProviderProbe {
                provider: PROVIDER_ID.into(),
                available: false,
                authenticated: false,
                account: None,
                host: host.trim().to_string(),
                problem: Some(problem),
            },
        }
    }

    fn create_hosted_repository(
        &self,
        request: &CreateHostedRepositoryRequest,
    ) -> HostedRepositoryCreationOutcome {
        if request.provider != PROVIDER_ID {
            return not_created(format!(
                "The GitHub CLI publisher cannot handle provider `{}`.",
                request.provider
            ));
        }
        if request.visibility == RepositoryVisibility::Internal {
            return not_created(
                "The GitHub CLI publisher does not create internal repositories. Choose public or private visibility and try again."
                    .to_owned(),
            );
        }
        let host = match normalize_host(&request.host) {
            Ok(host) => host,
            Err(message) => return not_created(message),
        };
        let owner = match normalize_owner(&request.owner) {
            Ok(owner) => owner,
            Err(message) => return not_created(message),
        };
        let name = match normalize_repository_name(&request.name) {
            Ok(name) => name,
            Err(message) => return not_created(message),
        };
        self.create_and_verify(request, host, owner, name)
    }
}

fn normalize_host(host: &str) -> Result<String, String> {
    let host = host.trim();
    if host.is_empty()
        || host.contains("://")
        || host.contains('/')
        || host.contains('\\')
        || host.chars().any(|character| {
            character.is_whitespace()
                || character.is_control()
                || !(character.is_ascii_alphanumeric()
                    || matches!(character, '.' | '-' | ':' | '[' | ']'))
        })
    {
        return Err(
            "The Git hosting host must be a hostname such as `github.com` (optionally with a port), without a URL scheme, path, whitespace, or control characters."
                .into(),
        );
    }
    Ok(host.to_ascii_lowercase())
}

fn normalize_owner(value: &str) -> Result<String, String> {
    let value = value.trim();
    if !valid_repository_component(value) {
        return Err(
            "The GitHub owner must be one account or organization identifier, without a path, whitespace, control characters, or unsupported punctuation. GitDash verifies the exact owner with GitHub before creation."
                .into(),
        );
    }
    Ok(value.to_string())
}

fn normalize_repository_name(value: &str) -> Result<String, String> {
    let value = value.trim();
    if !valid_repository_component(value) || value.len() > 100 {
        return Err(
            "The GitHub repository name must be 1–100 ASCII letters, numbers, `.`, `_`, or `-`."
                .into(),
        );
    }
    Ok(value.to_string())
}

fn valid_repository_component(value: &str) -> bool {
    !value.is_empty()
        && !matches!(value, "." | "..")
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
}

fn verify_identity(
    repository: &GitHubRepository,
    host: &str,
    requested_owner: &str,
    requested_name: &str,
    requested_visibility: RepositoryVisibility,
) -> Result<(), String> {
    let requested_full_name = format!("{requested_owner}/{requested_name}");
    let returned_full_name = format!("{}/{}", repository.owner.login, repository.name);
    if !repository
        .full_name
        .eq_ignore_ascii_case(&requested_full_name)
        || !returned_full_name.eq_ignore_ascii_case(&requested_full_name)
    {
        return Err(format!(
            "GitHub returned a different repository identity after creating {requested_full_name} on {host}. GitDash will not attach that remote; inspect the hosted repository before retrying."
        ));
    }

    let expected_private = requested_visibility == RepositoryVisibility::Private;
    let returned_visibility = repository
        .visibility
        .as_deref()
        .unwrap_or(if repository.private {
            "private"
        } else {
            "public"
        });
    let expected_visibility = match requested_visibility {
        RepositoryVisibility::Public => "public",
        RepositoryVisibility::Private => "private",
        RepositoryVisibility::Internal => "internal",
    };
    if repository.private != expected_private || returned_visibility != expected_visibility {
        return Err(format!(
            "GitHub returned `{returned_visibility}` visibility for {requested_full_name}, but `{expected_visibility}` was requested. GitDash will not attach that remote; inspect its settings before retrying."
        ));
    }
    if repository.html_url.trim().is_empty()
        || repository.ssh_url.trim().is_empty()
        || repository.clone_url.trim().is_empty()
    {
        return Err(format!(
            "GitHub returned incomplete clone URLs for {requested_full_name} on {host}. GitDash will not attach an unverified remote."
        ));
    }
    if !https_target_matches(
        &repository.html_url,
        host,
        &format!("/{requested_full_name}"),
        false,
    ) || !ssh_target_matches(&repository.ssh_url, host, &requested_full_name)
        || !https_target_matches(
            &repository.clone_url,
            host,
            &format!("/{requested_full_name}.git"),
            true,
        )
    {
        return Err(format!(
            "GitHub returned URLs that do not identify {requested_full_name} on {host}. GitDash will not hand an unexpected remote to the local publish operation."
        ));
    }
    Ok(())
}

fn https_target_matches(url: &str, host: &str, path: &str, require_git_suffix: bool) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    let Ok(expected_host) = reqwest::Url::parse(&format!("https://{host}")) else {
        return false;
    };
    let actual_path = if require_git_suffix {
        url.path()
    } else {
        url.path().trim_end_matches('/')
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url
            .host_str()
            .zip(expected_host.host_str())
            .is_some_and(|(actual, expected)| actual.eq_ignore_ascii_case(expected))
        && url.port_or_known_default() == expected_host.port_or_known_default()
        && actual_path.eq_ignore_ascii_case(path)
}

fn ssh_target_matches(url: &str, host: &str, repository: &str) -> bool {
    let Ok(expected_host) = reqwest::Url::parse(&format!("https://{host}")) else {
        return false;
    };
    let Some(expected_hostname) = expected_host.host_str() else {
        return false;
    };
    let expected_path = format!("{repository}.git");

    if let Some(rest) = url.strip_prefix("git@") {
        let Some((actual_host, actual_path)) = rest.rsplit_once(':') else {
            return false;
        };
        return actual_host
            .trim_matches(|character| matches!(character, '[' | ']'))
            .eq_ignore_ascii_case(expected_hostname)
            && actual_path.eq_ignore_ascii_case(&expected_path);
    }

    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    url.scheme() == "ssh"
        && url.username() == "git"
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url
            .host_str()
            .is_some_and(|actual| actual.eq_ignore_ascii_case(expected_hostname))
        && url
            .path()
            .trim_start_matches('/')
            .eq_ignore_ascii_case(&expected_path)
}

fn not_created(message: String) -> HostedRepositoryCreationOutcome {
    HostedRepositoryCreationOutcome::NotCreated { message }
}

fn outcome_unknown(
    host: &str,
    repository: &str,
    message: String,
) -> HostedRepositoryCreationOutcome {
    HostedRepositoryCreationOutcome::OutcomeUnknown {
        message,
        web_url: Some(inspection_url(host, repository)),
    }
}

fn created_but_not_attachable(
    host: &str,
    repository: &str,
    message: String,
) -> HostedRepositoryCreationOutcome {
    HostedRepositoryCreationOutcome::CreatedButNotAttachable {
        message,
        web_url: Some(inspection_url(host, repository)),
    }
}

fn inspection_url(host: &str, repository: &str) -> String {
    format!("https://{host}/{repository}")
}

fn probe_failure_message(failure: GhRunFailure) -> String {
    match failure {
        GhRunFailure::Missing => {
            "GitHub CLI (`gh`) was not found. Install it, then run `gh auth login` and try again."
                .into()
        }
        GhRunFailure::TimedOut => {
            "GitHub CLI timed out while starting. Check the local installation and try again."
                .into()
        }
        GhRunFailure::Start => {
            "GitHub CLI could not be started. Check the installation and executable permissions, then try again."
                .into()
        }
        GhRunFailure::Wait | GhRunFailure::Output => {
            "GitHub CLI stopped responding correctly. Close any stuck `gh` process, update the CLI, and try again."
                .into()
        }
    }
}

fn run_failure_action(failure: GhRunFailure) -> &'static str {
    match failure {
        GhRunFailure::Missing => "`gh` was not found. Install GitHub CLI and try again.",
        GhRunFailure::TimedOut => {
            "the `gh` call timed out. Check the network and the hosted repository before retrying."
        }
        GhRunFailure::Start => {
            "`gh` could not be started. Check its installation and executable permissions."
        }
        GhRunFailure::Wait | GhRunFailure::Output => {
            "`gh` did not complete with a readable response. Update GitHub CLI and try again."
        }
    }
}

fn precreation_failure_action(failure: GhRunFailure) -> &'static str {
    match failure {
        GhRunFailure::Missing => "`gh` was not found. Install GitHub CLI and try again.",
        GhRunFailure::TimedOut => {
            "the owner lookup timed out. Check the network and GitHub authentication, then try again."
        }
        GhRunFailure::Start => {
            "`gh` could not be started. Check its installation and executable permissions."
        }
        GhRunFailure::Wait | GhRunFailure::Output => {
            "`gh` did not complete the owner lookup with a readable response. Update GitHub CLI and try again."
        }
    }
}

fn exit_suffix(code: Option<i32>) -> String {
    code.map(|code| format!(" (exit code {code})"))
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct GitHubUser {
    login: String,
}

#[derive(Deserialize)]
struct GitHubOwner {
    login: String,
}

#[derive(Deserialize)]
struct GitHubRepository {
    id: u64,
    owner: GitHubOwner,
    name: String,
    full_name: String,
    html_url: String,
    ssh_url: String,
    clone_url: String,
    private: bool,
    visibility: Option<String>,
    size: u64,
}

trait GhRunner: Send + Sync {
    fn invoke(&self, host: &str, args: &[String]) -> Result<GhOutput, GhRunFailure>;
}

struct ProcessGhRunner;

impl GhRunner for ProcessGhRunner {
    fn invoke(&self, host: &str, args: &[String]) -> Result<GhOutput, GhRunFailure> {
        run_process(
            Path::new(GH_EXECUTABLE),
            host,
            args,
            GH_CALL_TIMEOUT,
            CredentialSource::InheritEnvironment,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const USER: &str = include_str!("fixtures/user.json");
    const PUBLIC_REPOSITORY: &str = include_str!("fixtures/public_repository.json");
    const PRIVATE_REPOSITORY: &str = include_str!("fixtures/private_repository.json");
    const EMPTY_BRANCHES: &str = include_str!("fixtures/empty_branches.json");
    const NON_EMPTY_BRANCHES: &str = include_str!("fixtures/non_empty_branches.json");
    const MALFORMED_REPOSITORY: &str = include_str!("fixtures/malformed_repository.json");
    const MISMATCHED_URL_REPOSITORY: &str = include_str!("fixtures/mismatched_url_repository.json");
    const MISMATCHED_PATH_REPOSITORY: &str =
        include_str!("fixtures/mismatched_path_repository.json");

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Call {
        host: String,
        args: Vec<String>,
    }

    #[derive(Clone)]
    struct FakeGh {
        responses: Arc<Mutex<VecDeque<Result<GhOutput, GhRunFailure>>>>,
        calls: Arc<Mutex<Vec<Call>>>,
    }

    impl FakeGh {
        fn scripted(responses: Vec<Result<GhOutput, GhRunFailure>>) -> Self {
            Self {
                responses: Arc::new(Mutex::new(responses.into())),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl GhRunner for FakeGh {
        fn invoke(&self, host: &str, args: &[String]) -> Result<GhOutput, GhRunFailure> {
            self.calls.lock().unwrap().push(Call {
                host: host.into(),
                args: args.to_vec(),
            });
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .expect("fake gh received an unscripted call")
        }
    }

    fn success(stdout: &str) -> Result<GhOutput, GhRunFailure> {
        Ok(GhOutput {
            success: true,
            code: Some(0),
            stdout: stdout.into(),
        })
    }

    fn command_failure(stdout: &str) -> Result<GhOutput, GhRunFailure> {
        Ok(GhOutput {
            success: false,
            code: Some(1),
            stdout: stdout.into(),
        })
    }

    fn request(
        visibility: RepositoryVisibility,
        transport: CloneTransport,
    ) -> CreateHostedRepositoryRequest {
        CreateHostedRepositoryRequest {
            provider: PROVIDER_ID.into(),
            host: "github.com".into(),
            owner: "octocat".into(),
            name: "gitdash-demo".into(),
            description: Some("Created by GitDash".into()),
            visibility,
            transport,
        }
    }

    fn successful_publisher(repository: &str) -> (GitHubCliPublisher, FakeGh) {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            success(""),
            success(repository),
            success(EMPTY_BRANCHES),
        ]);
        (
            GitHubCliPublisher::with_runner(Arc::new(fake.clone())),
            fake,
        )
    }

    fn created_receipt(outcome: HostedRepositoryCreationOutcome) -> HostedRepositoryReceipt {
        match outcome {
            HostedRepositoryCreationOutcome::Created { receipt } => receipt,
            other => panic!("expected a created outcome, got {other:?}"),
        }
    }

    fn not_created_message(outcome: HostedRepositoryCreationOutcome) -> String {
        match outcome {
            HostedRepositoryCreationOutcome::NotCreated { message } => message,
            other => panic!("expected a not-created outcome, got {other:?}"),
        }
    }

    fn not_attachable_message(outcome: HostedRepositoryCreationOutcome) -> String {
        match outcome {
            HostedRepositoryCreationOutcome::CreatedButNotAttachable { message, web_url } => {
                assert_eq!(
                    web_url.as_deref(),
                    Some("https://github.com/octocat/gitdash-demo")
                );
                message
            }
            other => panic!("expected a created-but-not-attachable outcome, got {other:?}"),
        }
    }

    #[test]
    fn probe_distinguishes_signed_out_without_exposing_cli_output() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            command_failure("ghp_SECRET_MUST_NOT_ESCAPE"),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let probe = publisher.probe("github.com");

        assert!(probe.available);
        assert!(!probe.authenticated);
        assert_eq!(probe.account, None);
        let problem = probe.problem.unwrap();
        assert!(problem.contains("gh auth login --hostname github.com"));
        assert!(!problem.contains("ghp_SECRET_MUST_NOT_ESCAPE"));
    }

    #[test]
    fn probe_normalizes_host_case_and_rejects_control_characters_before_gh_runs() {
        let normalized_fake = FakeGh::scripted(vec![success("gh version 2"), success(USER)]);
        let normalized_publisher =
            GitHubCliPublisher::with_runner(Arc::new(normalized_fake.clone()));

        let probe = normalized_publisher.probe(" GitHub.COM ");

        assert_eq!(probe.host, "github.com");
        assert!(probe.authenticated);
        assert!(normalized_fake
            .calls()
            .iter()
            .all(|call| call.host == "github.com"));

        let invalid_fake = FakeGh::scripted(Vec::new());
        let invalid_publisher = GitHubCliPublisher::with_runner(Arc::new(invalid_fake.clone()));
        let invalid = invalid_publisher.probe("github.com\0unexpected");

        assert!(!invalid.available);
        assert!(!invalid.authenticated);
        assert!(invalid.problem.is_some());
        assert!(invalid_fake.calls().is_empty());
    }

    #[test]
    fn public_create_returns_the_verified_ssh_remote_without_local_git_options() {
        let (publisher, fake) = successful_publisher(PUBLIC_REPOSITORY);

        let receipt =
            created_receipt(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert_eq!(receipt.repository_id, "1001");
        assert_eq!(
            receipt.remote_url,
            "git@github.com:octocat/gitdash-demo.git"
        );
        assert_eq!(receipt.visibility, RepositoryVisibility::Public);
        let calls = fake.calls();
        assert!(calls.iter().all(|call| call.host == "github.com"));
        assert!(calls.iter().all(|call| {
            call.args.first().map(String::as_str) != Some("git")
                && !call.args.iter().any(|argument| {
                    matches!(
                        argument.as_str(),
                        "--source" | "--push" | "--clone" | "--remote"
                    )
                })
        }));
        assert!(calls.iter().all(|call| {
            !call
                .args
                .windows(2)
                .any(|pair| pair[0] == "auth" && pair[1] == "switch")
        }));
        let create = calls
            .iter()
            .find(|call| call.args.starts_with(&["repo".into(), "create".into()]))
            .unwrap();
        assert!(create.args.contains(&"--public".into()));
        assert!(!create.args.contains(&"--private".into()));
    }

    #[test]
    fn private_create_returns_the_verified_https_remote() {
        let (publisher, fake) = successful_publisher(PRIVATE_REPOSITORY);

        let receipt = created_receipt(publisher.create_hosted_repository(&request(
            RepositoryVisibility::Private,
            CloneTransport::Https,
        )));

        assert_eq!(
            receipt.remote_url,
            "https://github.com/octocat/gitdash-demo.git"
        );
        assert_eq!(receipt.visibility, RepositoryVisibility::Private);
        let create = fake
            .calls()
            .into_iter()
            .find(|call| call.args.starts_with(&["repo".into(), "create".into()]))
            .unwrap();
        assert!(create.args.contains(&"--private".into()));
        assert!(!create.args.contains(&"--public".into()));
    }

    #[test]
    fn internal_visibility_is_rejected_before_gh_runs() {
        let fake = FakeGh::scripted(Vec::new());
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake.clone()));

        let error = not_created_message(publisher.create_hosted_repository(&request(
            RepositoryVisibility::Internal,
            CloneTransport::Ssh,
        )));

        assert!(error.contains("does not create internal repositories"));
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn invalid_owner_and_repository_names_are_not_ambiguous_create_attempts() {
        let long_name = "x".repeat(101);
        let cases = [
            ("owner/other", "valid-name", "owner"),
            ("owner", "..", "repository name"),
            ("owner", long_name.as_str(), "repository name"),
        ];

        for (owner, name, expected_problem) in cases {
            let fake = FakeGh::scripted(Vec::new());
            let publisher = GitHubCliPublisher::with_runner(Arc::new(fake.clone()));
            let mut request = request(RepositoryVisibility::Private, CloneTransport::Ssh);
            request.owner = owner.into();
            request.name = name.into();

            let message = not_created_message(publisher.create_hosted_repository(&request));

            assert!(message.contains(expected_problem), "{message}");
            assert!(fake.calls().is_empty(), "invalid input must not start gh");
        }
    }

    #[test]
    fn owner_lookup_failures_are_safe_to_retry_without_starting_creation() {
        let owner_failures = [
            command_failure("provider output must remain private"),
            success("{not valid json"),
            success(r#"{"login":"different-owner"}"#),
        ];

        for owner_failure in owner_failures {
            let fake =
                FakeGh::scripted(vec![success("gh version 2"), success(USER), owner_failure]);
            let publisher = GitHubCliPublisher::with_runner(Arc::new(fake.clone()));

            let message = not_created_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Private,
                CloneTransport::Ssh,
            )));

            assert!(message.contains("No repository creation was attempted"));
            assert!(!message.contains("provider output must remain private"));
            assert!(fake
                .calls()
                .iter()
                .all(|call| { !call.args.starts_with(&["repo".into(), "create".into()]) }));
        }
    }

    #[test]
    fn owner_lookup_accepts_a_provider_validated_managed_user_identifier() {
        let fake = FakeGh::scripted(vec![success(r#"{"login":"enterprise_user_SHORT"}"#)]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let owner = publisher
            .resolve_owner("github.example", "enterprise_user_SHORT")
            .unwrap();

        assert_eq!(owner, "enterprise_user_SHORT");
    }

    #[test]
    fn creation_uses_the_provider_canonical_owner_casing() {
        let (publisher, fake) = successful_publisher(PUBLIC_REPOSITORY);
        let mut request = request(RepositoryVisibility::Public, CloneTransport::Ssh);
        request.owner = "OctoCat".into();

        let receipt = created_receipt(publisher.create_hosted_repository(&request));

        assert_eq!(receipt.owner, "octocat");
        let create = fake
            .calls()
            .into_iter()
            .find(|call| call.args.starts_with(&["repo".into(), "create".into()]))
            .unwrap();
        assert_eq!(create.args[2], "octocat/gitdash-demo");
    }

    #[test]
    fn a_remote_populated_before_verification_is_refused() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            success(""),
            success(PUBLIC_REPOSITORY),
            success(NON_EMPTY_BRANCHES),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let error =
            not_attachable_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert!(error.contains("it is not empty"));
        assert!(error.contains("will not attach or publish"));
    }

    #[test]
    fn malformed_repository_json_fails_closed() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            success(""),
            success(MALFORMED_REPOSITORY),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let error =
            not_attachable_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert!(error.contains("unreadable repository response"));
    }

    #[test]
    fn a_repository_url_for_another_host_fails_closed() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            success(""),
            success(MISMATCHED_URL_REPOSITORY),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let error =
            not_attachable_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert!(error.contains("URLs that do not identify"));
        assert!(error.contains("will not hand an unexpected remote"));
    }

    #[test]
    fn a_repository_url_for_another_path_fails_closed() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            success(""),
            success(MISMATCHED_PATH_REPOSITORY),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let error =
            not_attachable_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert!(error.contains("URLs that do not identify"));
    }

    #[test]
    fn create_timeout_reports_the_unknown_remote_outcome() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            Err(GhRunFailure::TimedOut),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let outcome = publisher
            .create_hosted_repository(&request(RepositoryVisibility::Public, CloneTransport::Ssh));

        assert!(matches!(
            outcome,
            HostedRepositoryCreationOutcome::OutcomeUnknown { message, web_url }
                if message.contains("may have been created")
                    && message.contains("before retrying")
                    && web_url.as_deref() == Some("https://github.com/octocat/gitdash-demo")
        ));
    }

    #[test]
    fn create_completion_failures_preserve_the_unknown_outcome() {
        for failure in [GhRunFailure::Wait, GhRunFailure::Output] {
            let fake = FakeGh::scripted(vec![
                success("gh version 2"),
                success(USER),
                success(USER),
                Err(failure),
            ]);
            let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

            let outcome = publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            ));

            assert!(matches!(
                outcome,
                HostedRepositoryCreationOutcome::OutcomeUnknown { web_url, .. }
                    if web_url.as_deref() == Some("https://github.com/octocat/gitdash-demo")
            ));
        }
    }

    #[test]
    fn readback_transport_failure_is_created_but_not_attachable() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            success(""),
            Err(GhRunFailure::TimedOut),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let message =
            not_attachable_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert!(message.contains("created"));
        assert!(message.contains("could not verify"));
    }

    #[test]
    fn create_start_failure_is_safe_to_retry() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            Err(GhRunFailure::Start),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let message =
            not_created_message(publisher.create_hosted_repository(&request(
                RepositoryVisibility::Public,
                CloneTransport::Ssh,
            )));

        assert!(message.contains("could not start repository creation"));
    }

    #[test]
    fn create_nonzero_exit_preserves_the_unknown_outcome() {
        let fake = FakeGh::scripted(vec![
            success("gh version 2"),
            success(USER),
            success(USER),
            command_failure("secret provider output"),
        ]);
        let publisher = GitHubCliPublisher::with_runner(Arc::new(fake));

        let outcome = publisher
            .create_hosted_repository(&request(RepositoryVisibility::Public, CloneTransport::Ssh));

        assert!(matches!(
            outcome,
            HostedRepositoryCreationOutcome::OutcomeUnknown { message, web_url }
                if message.contains("could not create")
                    && message.contains("exit code 1")
                    && !message.contains("secret provider output")
                    && web_url.as_deref() == Some("https://github.com/octocat/gitdash-demo")
        ));
    }
}
