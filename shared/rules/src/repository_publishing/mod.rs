//! Publishing a local project that has never had a remote: optionally creating an empty hosted
//! repository first, then letting the engine attach it and push under an expected-old guard.
//!
//! Creating is the step that cannot be taken back, so its outcome decides everything after it.
//! Only a creation proven not to have happened may be tried again; a target whose creation is
//! unresolved stays blocked, because a second request could make a second repository.

pub mod view;

use gitdash_core::Repo;
use serde::{Deserialize, Serialize};
use specta::Type;

/// The only provider GitDash creates repositories with today.
pub const GITHUB: &str = "github";
pub const DEFAULT_HOST: &str = "github.com";
pub const REMOTE_NAME: &str = "origin";

/// Visibility understood across hosting providers.
#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum RepositoryVisibility {
    Public,
    #[default]
    Private,
    Internal,
}

/// Which clone URL GitDash attaches after a hosted repository is created.
#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum CloneTransport {
    #[default]
    Ssh,
    Https,
}

impl RepositoryVisibility {
    pub fn word(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
            Self::Internal => "internal",
        }
    }
}

/// Where the published branch goes.
#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Destination {
    /// An empty repository the user made, by its clone URL.
    #[default]
    ProvidedRemoteUrl,
    /// A repository GitDash creates with GitHub's own command-line tool.
    GithubCli,
}

#[derive(Serialize, Type, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Configure,
    CreatingHostedRepository,
    Publishing,
    /// The engine did not confirm the push. A created repository is kept, so Retry pushes again.
    PublicationIncomplete,
    /// Whether a repository was created is not known. Nothing goes on until the user has looked.
    CreationInspectionRequired,
    Complete,
}

impl Phase {
    pub fn is_busy(self) -> bool {
        matches!(self, Self::CreatingHostedRepository | Self::Publishing)
    }

    /// Something has to be finished or looked at before another project can be started.
    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::PublicationIncomplete | Self::CreationInspectionRequired
        )
    }
}

/// What a new hosted repository is called by default: the folder's name.
pub fn repository_name(path: &str) -> String {
    let last = path.split(['/', '\\']).rfind(|part| !part.is_empty());
    let Some(name) = last else {
        return String::new();
    };
    let cut = name.len().saturating_sub(4);
    match name.get(cut..) {
        Some(suffix) if suffix.eq_ignore_ascii_case(".git") => name[..cut].to_string(),
        _ => name.to_string(),
    }
}

/// One hosted repository, however its parts were spelled.
pub fn creation_target_key(provider: &str, host: &str, owner: &str, name: &str) -> String {
    [provider, host, owner, name]
        .map(|part| part.trim().to_lowercase())
        .join("\u{0}")
}

/// A fresh reading shows exactly this branch and commit published to exactly this remote.
pub fn confirms_published_state(
    fresh: &Repo,
    confirmed: &Repo,
    remote_name: &str,
    remote_url: &str,
) -> bool {
    fresh.branch == confirmed.branch
        && fresh.head_oid == confirmed.head_oid
        && fresh.remotes.len() == 1
        && fresh.remotes[0] == remote_name
        && fresh.remote_url == remote_url
        && fresh.upstream_remote == remote_name
        && fresh.upstream_remote_ref == format!("refs/heads/{}", confirmed.branch)
        && fresh.upstream_oid == confirmed.head_oid
}

/// The repository is still what the user reviewed. On a retry the remote attached by the attempt
/// before is allowed, and nothing else.
pub fn matches_confirmed_local_state(
    current: &Repo,
    reviewed: &Repo,
    remote_name: &str,
    known_url: &str,
    allow_matching_remote: bool,
) -> bool {
    if current.branch != reviewed.branch
        || current.head_oid != reviewed.head_oid
        || !current.upstream.is_empty()
    {
        return false;
    }
    if current.remotes.is_empty() {
        return true;
    }
    allow_matching_remote
        && current.remotes.len() == 1
        && current.remotes[0] == remote_name
        && current.remote_url == known_url
}

/// What a press of Publish is checked against.
pub struct Request<'a> {
    pub target: Option<&'a Repo>,
    pub phase: Phase,
    pub destination: Destination,
    pub provided_remote_url: &'a str,
    pub host: &'a str,
    pub owner: &'a str,
    pub name: &'a str,
    /// This exact target's creation was asked for before and its outcome is unresolved.
    pub unresolved: bool,
    pub hosted: bool,
    pub probe: Option<ProbeCheck<'a>>,
}

/// What a check of the provider found, as far as Publish cares.
pub struct ProbeCheck<'a> {
    pub host: &'a str,
    pub available: bool,
    pub authenticated: bool,
}

/// Why Publish cannot go ahead, or nothing.
pub fn refusal(request: &Request) -> Option<&'static str> {
    let Some(target) = request.target else {
        return Some("Choose a committed local repository.");
    };
    if !crate::repository::state::can_publish_project(target)
        && request.phase != Phase::PublicationIncomplete
    {
        return Some(
            "This repository must have a current branch and commit, no upstream, and no \
             configured remotes.",
        );
    }
    if request.destination == Destination::ProvidedRemoteUrl {
        if request.provided_remote_url.trim().is_empty() {
            return Some("Enter the clone URL of an empty remote repository.");
        }
        return None;
    }
    let host = request.host.trim();
    if host.is_empty() {
        return Some("Enter the GitHub host.");
    }
    if request.owner.trim().is_empty() {
        return Some("Enter the GitHub owner or organization.");
    }
    if request.name.trim().is_empty() {
        return Some("Enter the new GitHub repository name.");
    }
    if request.unresolved {
        return Some(
            "GitDash will not repeat a create request whose outcome was unresolved. Change the \
             host, owner, or repository name, or attach a verified empty remote URL instead.",
        );
    }
    let probed = request
        .probe
        .as_ref()
        .is_some_and(|probe| probe.host == host && probe.available && probe.authenticated);
    if !request.hosted && !probed {
        return Some(
            "Check gh for this exact host and confirm the signed-in account before creating the \
             remote.",
        );
    }
    None
}

/// Opening the wizard for another repository while this one needs attention.
pub fn finish_first(phase: Phase, rel: &str) -> String {
    let action = if phase == Phase::CreationInspectionRequired {
        "Inspect the unresolved hosted-repository creation"
    } else {
        "Finish or review the incomplete publish"
    };
    format!("{action} for {rel} before starting another.")
}

pub const STILL_BLOCKED: &str = "The inspected host/owner/name remains blocked from another \
                                 create request in this session. Change the target or use a \
                                 verified empty remote URL.";
pub const HOST_TO_CHECK: &str = "Enter the GitHub host to check.";
pub const STARTED_FIRST: &str =
    "Another repository operation started first. Try again when it finishes.";
pub const CHANGED_SINCE_REVIEW: &str = "The branch, HEAD, upstream, or configured remotes \
                                        changed after this review. Reopen the wizard from the \
                                        fresh repository state.";
pub const NO_RECEIPT: &str = "The engine returned no publish receipt.";
pub const NOT_CONFIRMED: &str = "The engine reported success, but the refreshed repository state \
                                 did not confirm the exact remote and upstream.";
pub const ALREADY_PUBLISHED: &str = "A refreshed repository state confirms the exact branch, \
                                     HEAD, and remote URL were already published.";
pub const RECEIPT_INCOMPLETE: &str = "The engine receipt was incomplete, but a fresh probe \
                                      confirms the exact branch and HEAD were published.";
pub const ROW_NOT_REFRESHED: &str =
    "The engine confirmed the publish, but GitDash could not refresh the repository row.";

/// The receipt GitDash writes when the repository itself shows the push happened.
pub fn published(branch: &str, seen_in: &str) -> String {
    format!("Published {branch}; confirmed from the {seen_in} upstream state")
}

/// The creation step ended without an answer, so it may have reached the provider.
pub fn creation_unanswered(problem: &str) -> String {
    format!(
        "The hosted-repository creation task stopped without a result: {problem}. Inspect the \
         exact requested target before retrying."
    )
}

pub fn probe_failed(problem: &str) -> String {
    format!("The repository-publishing probe task crashed: {problem}")
}

pub fn unknown_provider(provider: &str) -> String {
    format!(
        "No repository-publishing provider is called `{provider}`. Choose a supported provider \
         and try again."
    )
}

/// The push did not finish. `reason` has had its addresses taken out already.
pub fn publication_incomplete(reason: &str, created: Option<(&str, &str)>) -> String {
    let created = match created {
        Some((owner, name)) => format!("GitHub created {owner}/{name}. "),
        None => String::new(),
    };
    format!(
        "{created}Publishing did not finish: {reason} If a matching {REMOTE_NAME} remote was \
         attached, GitDash left it in place so Retry can continue safely."
    )
}
