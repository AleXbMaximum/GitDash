//! What the Publish local project wizard shows, and the menu item that opens it.

use super::{CloneTransport, Destination, Phase, RepositoryVisibility, REMOTE_NAME};
use crate::phrase::Phrase;
use gitdash_core::Repo;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Everything the wizard is drawn from.
pub struct Input<'a> {
    /// The listed repositories it can publish.
    pub eligible: &'a [&'a Repo],
    pub target: Option<&'a Repo>,
    pub phase: Phase,
    pub destination: Destination,
    pub probing: bool,
    pub probe: Option<Probe<'a>>,
    pub hosted: Option<Hosted<'a>>,
    pub issue: Option<Issue<'a>>,
    pub error: Option<&'a str>,
    pub warning: Option<&'a str>,
    pub provided_remote_url: &'a str,
    pub host: &'a str,
    pub owner: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub visibility: RepositoryVisibility,
    pub transport: CloneTransport,
}

pub struct Probe<'a> {
    pub host: &'a str,
    pub available: bool,
    pub authenticated: bool,
    pub account: Option<&'a str>,
    pub problem: Option<&'a str>,
}

/// The hosted repository that was created and verified empty.
pub struct Hosted<'a> {
    pub host: &'a str,
    pub owner: &'a str,
    pub name: &'a str,
    pub remote_url: &'a str,
    pub visibility: RepositoryVisibility,
}

/// A creation whose outcome GitDash cannot vouch for.
pub struct Issue<'a> {
    /// Nobody knows whether it was created. Otherwise it was, but cannot be attached.
    pub unknown: bool,
    pub message: &'a str,
    pub web_url: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PublishProjectView {
    pub menu: PublishMenu,
    pub title: String,
    /// Creating or pushing: the dialog stays open and nothing can be changed.
    pub busy: bool,
    pub remote_name: String,
    pub target: Option<PublishTarget>,
    /// Shown while no repository is chosen yet.
    pub chooser: Option<RepositoryChooser>,
    pub configure: Option<Configure>,
    pub progress: Option<String>,
    pub hosted: Option<HostedSummary>,
    pub issue: Option<IssueView>,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub success: Option<String>,
    pub dismiss: String,
    pub actions: Vec<PublishAction>,
}

/// The item in the window's menu that opens the wizard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PublishMenu {
    /// There is something to publish, or something to finish.
    pub available: bool,
    pub help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PublishTarget {
    pub path: String,
    pub branch: String,
    pub head_oid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RepositoryChooser {
    pub placeholder: String,
    pub choices: Vec<RepositoryChoice>,
    /// Why there is nothing to choose.
    pub empty: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RepositoryChoice {
    pub path: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Configure {
    pub destination: Destination,
    /// How the GitHub choice is labelled.
    pub github_choice: Phrase,
    pub remote_url: RemoteUrlField,
    pub github: GitHubFields,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RemoteUrlField {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct GitHubFields {
    pub host: String,
    pub owner: String,
    pub name: String,
    pub description: String,
    pub visibility: RepositoryVisibility,
    pub transport: CloneTransport,
    pub check: CheckButton,
    pub probe: Option<ProbeLine>,
    pub note: Phrase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CheckButton {
    pub label: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ProbeLine {
    /// Signed in and usable; otherwise the text says what is wrong.
    pub ok: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct HostedSummary {
    pub heading: String,
    pub location: String,
    pub remote_url: String,
    pub visibility: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct IssueView {
    pub heading: String,
    pub message: String,
    /// Where to look, when the provider said.
    pub inspect: Option<String>,
    pub advice: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PublishAction {
    pub act: PublishAct,
    pub label: String,
    pub primary: bool,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum PublishAct {
    Publish,
    /// Start a new draft.
    Reset,
    /// Back to setup without creating again.
    Acknowledge,
}

impl PublishProjectView {
    pub fn of(input: &Input) -> Self {
        let phase = input.phase;
        let busy = phase.is_busy();
        let configuring = !matches!(
            phase,
            Phase::Complete | Phase::PublicationIncomplete | Phase::CreationInspectionRequired
        );
        let target = input.target;
        Self {
            menu: PublishMenu {
                available: phase.needs_attention() || !input.eligible.is_empty(),
                help: if phase.needs_attention() {
                    "Review the project publishing state that needs attention"
                } else {
                    "Choose a listed committed repository with no remote"
                }
                .to_string(),
            },
            title: match phase {
                Phase::Complete => "Project published",
                Phase::PublicationIncomplete => "Publishing needs attention",
                Phase::CreationInspectionRequired => "Hosted repository needs inspection",
                _ => "Publish local project",
            }
            .to_string(),
            busy,
            remote_name: REMOTE_NAME.to_string(),
            target: target.map(|repo| PublishTarget {
                path: repo.path.clone(),
                branch: repo.branch.clone(),
                head_oid: repo.head_oid.clone(),
            }),
            chooser: target.is_none().then(|| chooser(input.eligible)),
            configure: (target.is_some() && configuring).then(|| configure(input)),
            progress: busy.then(|| match phase {
                Phase::CreatingHostedRepository => {
                    "Creating and verifying the empty GitHub repository…".to_string()
                }
                _ => {
                    let branch = target.map_or("the branch", |repo| repo.branch.as_str());
                    format!("Attaching {REMOTE_NAME} and publishing {branch}…")
                }
            }),
            hosted: input.hosted.as_ref().map(|hosted| HostedSummary {
                heading: "Hosted repository created".to_string(),
                location: format!("{}/{}/{}", hosted.host, hosted.owner, hosted.name),
                remote_url: hosted.remote_url.to_string(),
                visibility: format!("Visibility: {}", hosted.visibility.word()),
            }),
            issue: input.issue.as_ref().map(|issue| IssueView {
                heading: if issue.unknown {
                    "The creation outcome is unknown."
                } else {
                    "The repository may exist, but GitDash could not verify it for attachment."
                }
                .to_string(),
                message: issue.message.to_string(),
                inspect: issue.web_url.map(str::to_string),
                advice: "Inspect the exact host, owner, and repository name. GitDash will not \
                         repeat this create request in the current session; continue with a \
                         different target or a verified empty remote URL."
                    .to_string(),
            }),
            error: input.error.map(str::to_string),
            warning: input.warning.map(str::to_string),
            success: (phase == Phase::Complete).then(|| {
                let branch = target.map_or("", |repo| repo.branch.as_str());
                format!("{branch} is published and now tracks {REMOTE_NAME}/{branch}.")
            }),
            dismiss: if configuring { "Cancel" } else { "Close" }.to_string(),
            actions: actions(input),
        }
    }
}

fn chooser(eligible: &[&Repo]) -> RepositoryChooser {
    RepositoryChooser {
        placeholder: "Choose a committed repository with no remote…".to_string(),
        choices: eligible
            .iter()
            .map(|repo| RepositoryChoice {
                path: repo.path.clone(),
                label: format!("{} — {}", repo.rel, repo.branch),
            })
            .collect(),
        empty: eligible.is_empty().then(|| {
            "No listed repository is eligible. Publishing requires an existing commit on the \
             current branch, no upstream, and no configured remotes."
                .to_string()
        }),
    }
}

fn configure(input: &Input) -> Configure {
    let probe = input.probe.as_ref().map(|probe| {
        let ok = probe.available && probe.authenticated;
        let text = if ok {
            let account = probe.account.unwrap_or("an unknown account");
            format!("Signed in as {account} on {}", probe.host)
        } else {
            let problem = probe
                .problem
                .unwrap_or("gh is unavailable or not signed in");
            problem.to_string()
        };
        ProbeLine { ok, text }
    });
    Configure {
        destination: input.destination,
        github_choice: Phrase::plain("Create an empty GitHub repository with ").code("gh"),
        remote_url: RemoteUrlField {
            label: "Empty remote clone URL".to_string(),
            value: input.provided_remote_url.to_string(),
            placeholder: "git@host:owner/project.git".to_string(),
            help: "GitDash attaches this as origin and pushes the current branch. The remote \
                   must be empty."
                .to_string(),
        },
        github: GitHubFields {
            host: input.host.to_string(),
            owner: input.owner.to_string(),
            name: input.name.to_string(),
            description: input.description.to_string(),
            visibility: input.visibility,
            transport: input.transport,
            check: CheckButton {
                label: if input.probing {
                    "Checking gh…"
                } else {
                    "Check gh account"
                }
                .to_string(),
                enabled: !input.probing && !input.phase.is_busy(),
            },
            probe,
            note: Phrase::plain("Visibility is explicitly ")
                .strong(input.visibility.word())
                .and(". GitDash asks ")
                .code("gh")
                .and(
                    " only to create and verify the hosted repository; the engine alone adds \
                     origin and uses an expected-old guard that cannot replace a different \
                     remote commit.",
                ),
        },
    }
}

fn actions(input: &Input) -> Vec<PublishAction> {
    let action = |act, label: &str, primary, enabled| PublishAction {
        act,
        label: label.to_string(),
        primary,
        enabled,
    };
    match input.phase {
        Phase::Complete => vec![action(PublishAct::Reset, "Publish another…", false, true)],
        Phase::PublicationIncomplete => vec![
            action(
                PublishAct::Reset,
                "Start over — remote remains",
                false,
                true,
            ),
            action(PublishAct::Publish, "Retry publish", true, true),
        ],
        Phase::CreationInspectionRequired => vec![action(
            PublishAct::Acknowledge,
            "Return to setup without retrying creation",
            true,
            true,
        )],
        phase => {
            let label = match input.destination {
                Destination::GithubCli => "Create and publish",
                Destination::ProvidedRemoteUrl => "Attach and publish",
            };
            let enabled = input.target.is_some() && !phase.is_busy();
            vec![action(PublishAct::Publish, label, true, enabled)]
        }
    }
}
