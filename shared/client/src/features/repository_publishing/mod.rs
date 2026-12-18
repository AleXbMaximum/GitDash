//! Publishing a local project that has never had a remote, as one workflow: optionally create an
//! empty hosted repository, then let the engine attach it and push under an expected-old guard.
//!
//! The draft lives as long as the app, whether or not its dialog is open, so a publish that needs
//! attention is still there to finish after the dialog is closed or the page reloads. So does the
//! list of creations whose outcome is unresolved: only a typed `NotCreated` lets a target be
//! created again, because a second request could make a second repository.

mod redact;
#[cfg(test)]
mod tests;

use crate::api::window::{DialogContent, DialogKind};
use crate::dialogs::{self, Dialog, Reply};
use crate::engine::Call;
use crate::features::repository_catalog::scan;
use crate::operations::run::{self, Batch, Lease};
use crate::operations::{self, Holding};
use crate::ports::repository_publishing::{
    CreateHostedRepositoryRequest, HostedRepositoryCreationOutcome, HostedRepositoryReceipt,
    PublishProviderProbe,
};
use crate::ports::Ports;
use crate::store::{Ctx, State};
use gitdash_core::{Command, OpResult, Repo, Status};
use gitdash_rules::operation::receipt::{Receipt, Tone};
use gitdash_rules::operation::BusyKind;
use gitdash_rules::repository::state::can_publish_project;
use gitdash_rules::repository_publishing::view::{self, PublishProjectView};
use gitdash_rules::repository_publishing::{
    self as rules, creation_target_key, CloneTransport, Destination, Phase, ProbeCheck,
    RepositoryVisibility, Request, DEFAULT_HOST, GITHUB, REMOTE_NAME,
};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Publishing {
    draft: Draft,
    /// Creation targets whose outcome is unresolved, by [`creation_target_key`].
    unresolved: HashSet<String>,
    /// Checks of the provider, so that only the newest lands.
    probes: u32,
    changed: bool,
}

struct Draft {
    /// The repository as it was reviewed.
    target: Option<Repo>,
    destination: Destination,
    phase: Phase,
    probing: bool,
    probe: Option<PublishProviderProbe>,
    hosted: Option<HostedRepositoryReceipt>,
    issue: Option<Issue>,
    error: Option<String>,
    warning: Option<String>,
    remote_url: String,
    host: String,
    owner: String,
    name: String,
    description: String,
    visibility: RepositoryVisibility,
    transport: CloneTransport,
}

struct Issue {
    unknown: bool,
    message: String,
    web_url: Option<String>,
}

/// A line of the wizard the user types into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, specta::Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum PublishField {
    RemoteUrl,
    Host,
    Owner,
    Name,
    Description,
}

impl Default for Draft {
    fn default() -> Self {
        Self::of(None)
    }
}

impl Draft {
    fn of(target: Option<Repo>) -> Self {
        Self {
            name: target
                .as_ref()
                .map(|repo| rules::repository_name(&repo.path))
                .unwrap_or_default(),
            target,
            destination: Destination::default(),
            phase: Phase::Configure,
            probing: false,
            probe: None,
            hosted: None,
            issue: None,
            error: None,
            warning: None,
            remote_url: String::new(),
            host: DEFAULT_HOST.to_string(),
            owner: String::new(),
            description: String::new(),
            visibility: RepositoryVisibility::default(),
            transport: CloneTransport::default(),
        }
    }

    fn editable(&self) -> bool {
        self.phase == Phase::Configure
    }

    fn clear_outcome(&mut self) {
        self.hosted = None;
        self.issue = None;
        self.error = None;
        self.warning = None;
    }

    fn target_key(&self) -> String {
        creation_target_key(GITHUB, &self.host, &self.owner, &self.name)
    }

    /// The address the engine is to attach, as far as it is known yet.
    fn known_url(&self) -> String {
        match &self.hosted {
            Some(hosted) if !hosted.remote_url.is_empty() => hosted.remote_url.clone(),
            _ => self.remote_url.trim().to_string(),
        }
    }

    fn incomplete(&self, reason: &str) -> String {
        let created = self
            .hosted
            .as_ref()
            .map(|hosted| (hosted.owner.as_str(), hosted.name.as_str()));
        rules::publication_incomplete(&redact::text(self, reason), created)
    }
}

impl Publishing {
    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Change the draft, and say so.
    fn edit<T>(&mut self, change: impl FnOnce(&mut Draft) -> T) -> T {
        self.changed = true;
        change(&mut self.draft)
    }
}

pub(crate) fn view(state: &State) -> PublishProjectView {
    let publishing = &state.publishing;
    let draft = &publishing.draft;
    let repos = state.catalog.repos().iter().map(AsRef::as_ref);
    let eligible: Vec<&Repo> = repos.filter(|repo| can_publish_project(repo)).collect();
    PublishProjectView::of(&view::Input {
        eligible: &eligible,
        target: draft.target.as_ref(),
        phase: draft.phase,
        destination: draft.destination,
        probing: draft.probing,
        probe: draft.probe.as_ref().map(|probe| view::Probe {
            host: &probe.host,
            available: probe.available,
            authenticated: probe.authenticated,
            account: probe.account.as_deref(),
            problem: probe.problem.as_deref(),
        }),
        hosted: draft.hosted.as_ref().map(|hosted| view::Hosted {
            host: &hosted.host,
            owner: &hosted.owner,
            name: &hosted.name,
            remote_url: &hosted.remote_url,
            visibility: hosted.visibility,
        }),
        issue: draft.issue.as_ref().map(|issue| view::Issue {
            unknown: issue.unknown,
            message: &issue.message,
            web_url: issue.web_url.as_deref(),
        }),
        error: draft.error.as_deref(),
        warning: draft.warning.as_deref(),
        provided_remote_url: &draft.remote_url,
        host: &draft.host,
        owner: &draft.owner,
        name: &draft.name,
        description: &draft.description,
        visibility: draft.visibility,
        transport: draft.transport,
    })
}

/// Open the wizard, for one repository or to choose one. A publish that needs attention is shown
/// again instead, and another repository waits until it is finished.
pub(crate) fn open(ctx: &Ctx, path: Option<String>) {
    ctx.update(|state| {
        let asked = path.and_then(|path| state.catalog.repo(&path).map(|repo| (**repo).clone()));
        let publishing = &mut state.publishing;
        publishing.changed = true;
        let draft = &mut publishing.draft;
        // Starting over under a running publish would leave it writing into a fresh draft.
        if draft.phase.is_busy() {
            return;
        }
        if draft.phase.needs_attention() {
            if let Some(target) = &draft.target {
                let other = asked.as_ref().filter(|asked| asked.path != target.path);
                if other.is_some() {
                    draft.error = Some(rules::finish_first(draft.phase, &target.rel));
                }
                return;
            }
        }
        publishing.probes += 1;
        publishing.draft = Draft::of(asked.filter(can_publish_project));
    });
    dialogs::ask(ctx, |_| {
        let content = DialogContent::PublishProject;
        Some(Dialog::new(
            DialogKind::PublishProject,
            content,
            |_, _: Reply| {},
        ))
    });
}

pub(crate) fn choose(ctx: &Ctx, path: &str) {
    ctx.update(|state| {
        let found = state.catalog.repo(path);
        let repo = found
            .filter(|repo| can_publish_project(repo))
            .map(|repo| (**repo).clone());
        state.publishing.edit(|draft| {
            if draft.editable() {
                draft.name = repo
                    .as_ref()
                    .map(|repo| rules::repository_name(&repo.path))
                    .unwrap_or_default();
                draft.target = repo;
                draft.clear_outcome();
            }
        });
    });
}

pub(crate) fn set_destination(ctx: &Ctx, destination: Destination) {
    ctx.update(|state| {
        let publishing = &mut state.publishing;
        if !publishing.draft.editable() {
            return;
        }
        if publishing.draft.probing {
            publishing.probes += 1;
        }
        publishing.edit(|draft| {
            draft.probing = false;
            draft.destination = destination;
            draft.clear_outcome();
        });
    });
}

pub(crate) fn set_text(ctx: &Ctx, field: PublishField, value: String) {
    ctx.update(|state| {
        let publishing = &mut state.publishing;
        if !publishing.draft.editable() {
            return;
        }
        if field == PublishField::Host {
            // A check of the old host says nothing about the new one.
            publishing.probes += 1;
        }
        publishing.edit(|draft| {
            match field {
                PublishField::RemoteUrl => draft.remote_url = value,
                PublishField::Host => {
                    draft.probing = false;
                    draft.host = value;
                    draft.probe = None;
                }
                PublishField::Owner => draft.owner = value,
                PublishField::Name => draft.name = value,
                PublishField::Description => draft.description = value,
            }
            draft.error = None;
            draft.warning = None;
        });
    });
}

pub(crate) fn set_visibility(ctx: &Ctx, visibility: RepositoryVisibility) {
    configure(ctx, |draft| draft.visibility = visibility);
}

pub(crate) fn set_transport(ctx: &Ctx, transport: CloneTransport) {
    configure(ctx, |draft| draft.transport = transport);
}

fn configure(ctx: &Ctx, change: impl FnOnce(&mut Draft)) {
    ctx.update(|state| {
        state.publishing.edit(|draft| {
            if draft.editable() {
                change(draft);
                draft.error = None;
                draft.warning = None;
            }
        });
    });
}

/// Back to a fresh draft. Not while working, and not while a creation waits to be looked at.
pub(crate) fn reset(ctx: &Ctx) {
    ctx.update(|state| {
        let publishing = &mut state.publishing;
        let phase = publishing.draft.phase;
        if phase.is_busy() || phase == Phase::CreationInspectionRequired {
            return;
        }
        publishing.probes += 1;
        publishing.edit(|draft| *draft = Draft::of(None));
    });
}

/// The user has looked at an unresolved creation. Its target stays blocked.
pub(crate) fn acknowledge(ctx: &Ctx) {
    ctx.update(|state| {
        let publishing = &mut state.publishing;
        if publishing.draft.phase != Phase::CreationInspectionRequired {
            return;
        }
        publishing.probes += 1;
        publishing.edit(|draft| {
            draft.phase = Phase::Configure;
            draft.probing = false;
            draft.probe = None;
            draft.hosted = None;
            draft.issue = None;
            draft.warning = None;
            draft.error = Some(rules::STILL_BLOCKED.to_string());
        });
    });
}

/// Ask the provider whether it is installed and signed in for the host.
pub(crate) async fn check_account(ctx: Ctx) {
    let asked = ctx.update(|state| {
        let publishing = &mut state.publishing;
        let draft = &publishing.draft;
        let ready = draft.editable() && draft.destination == Destination::GithubCli;
        if !ready || draft.probing {
            return None;
        }
        let host = draft.host.trim().to_string();
        if host.is_empty() {
            publishing.edit(|draft| draft.error = Some(rules::HOST_TO_CHECK.to_string()));
            return None;
        }
        publishing.probes += 1;
        let probe = publishing.probes;
        publishing.edit(|draft| {
            draft.probing = true;
            draft.error = None;
        });
        Some((probe, host))
    });
    let Some((probe, host)) = asked else {
        return;
    };
    let answer = ctx
        .blocking(move |ports| Ok(probe_provider(ports, &host)))
        .await;
    let answer = answer.unwrap_or_else(|problem| Err(rules::probe_failed(&problem)));
    ctx.update(|state| {
        let publishing = &mut state.publishing;
        if publishing.probes != probe {
            return;
        }
        publishing.edit(|draft| {
            draft.probing = false;
            match answer {
                Ok(found) => {
                    draft.host = found.host.clone();
                    if draft.owner.is_empty() {
                        draft.owner = found.account.clone().unwrap_or_default();
                    }
                    draft.probe = Some(found);
                }
                Err(message) => {
                    draft.probe = None;
                    draft.error = Some(message);
                }
            }
        });
    });
}

/// What one press of Publish ends in, once the lease is given back.
enum Ended {
    /// The draft says how it went.
    Done,
    /// The repository changed after the review, so nothing was tried.
    Changed,
}

/// Create the hosted repository if asked to, then attach and push.
pub(crate) async fn publish(ctx: Ctx) {
    let started = ctx.update(|state| {
        let idle = !state.catalog.is_scanning() && state.operations.is_idle();
        let publishing = &mut state.publishing;
        let draft = &publishing.draft;
        let phase = draft.phase;
        let finished = matches!(phase, Phase::Complete | Phase::CreationInspectionRequired);
        if phase.is_busy() || finished || !idle {
            return None;
        }
        let unresolved = publishing.unresolved.contains(&draft.target_key());
        let refused = rules::refusal(&Request {
            target: draft.target.as_ref(),
            phase,
            destination: draft.destination,
            provided_remote_url: &draft.remote_url,
            host: &draft.host,
            owner: &draft.owner,
            name: &draft.name,
            unresolved,
            hosted: draft.hosted.is_some(),
            probe: draft.probe.as_ref().map(|probe| ProbeCheck {
                host: &probe.host,
                available: probe.available,
                authenticated: probe.authenticated,
            }),
        });
        if let Some(refused) = refused {
            publishing.edit(|draft| draft.error = Some(refused.to_string()));
            return None;
        }
        let target = draft.target.clone()?;
        publishing.edit(|draft| {
            draft.error = None;
            draft.warning = None;
            draft.issue = None;
            draft.phase = match (draft.destination, &draft.hosted) {
                (Destination::GithubCli, None) => Phase::CreatingHostedRepository,
                _ => Phase::Publishing,
            };
        });
        Some((target, phase))
    });
    let Some((target, previous)) = started else {
        return;
    };
    let Ok(lease) = Lease::take(&ctx, None, Holding::Transaction) else {
        edit(&ctx, |draft| {
            draft.phase = previous;
            draft.error = Some(rules::STARTED_FIRST.to_string());
        });
        return;
    };
    let retrying = previous == Phase::PublicationIncomplete;
    let ended = attempt(&ctx, &lease, &target, retrying).await;
    drop(lease);
    if let Ended::Changed = ended {
        edit(&ctx, |draft| {
            draft.phase = previous;
            draft.error = Some(rules::CHANGED_SINCE_REVIEW.to_string());
        });
    }
}

async fn attempt(ctx: &Ctx, lease: &Lease, target: &Repo, retrying: bool) -> Ended {
    let (current, known_url) = ctx.read(|state| {
        let current = state
            .catalog
            .repo(&target.path)
            .map(|repo| (**repo).clone());
        (current, state.publishing.draft.known_url())
    });
    let Some(current) = current else {
        return Ended::Changed;
    };
    if retrying && rules::confirms_published_state(&current, target, REMOTE_NAME, &known_url) {
        record(ctx, published(&current, "current"));
        edit(ctx, |draft| {
            draft.warning = Some(rules::ALREADY_PUBLISHED.to_string());
            draft.phase = Phase::Complete;
        });
        return Ended::Done;
    }
    let reviewed = |current: &Repo| {
        rules::matches_confirmed_local_state(current, target, REMOTE_NAME, &known_url, retrying)
    };
    if !reviewed(&current) {
        return Ended::Changed;
    }

    let remote_url = match create(ctx).await {
        Some(created) => created,
        None => known_url,
    };
    if !ctx.read(|state| state.publishing.draft.phase == Phase::Publishing) {
        return Ended::Done;
    }

    let call = ctx.read(|state| {
        let command = Command::PublishProject {
            branch: current.branch.clone(),
            remote: REMOTE_NAME.to_string(),
            remote_url: remote_url.clone(),
            expected_head: current.head_oid.clone(),
        };
        Call::of(&state.catalog.request(command).on([current.path.clone()]))
    });
    // Its receipt is kept only once the addresses are out of it.
    let batch = Batch {
        kind: BusyKind::Pushing,
        total: 1,
        keep_receipts: false,
        clear: Vec::new(),
    };
    let results = run::batch(ctx, batch, call, Some(lease.id())).await;
    let result = results.unwrap_or_default().into_iter().next();
    let result = ctx.read(|state| {
        result.map(|result| redact::receipt(&state.publishing.draft, Receipt::from(&result)))
    });
    if let Some(result) = &result {
        record(ctx, result.clone());
    }
    let fresh = scan::probe_for_workflow(ctx, vec![current.path.clone()]).await;
    let confirmed = fresh
        .as_ref()
        .and_then(|fresh| fresh.iter().find(|repo| repo.path == current.path));
    let succeeded = result
        .as_ref()
        .is_some_and(|result| result.tone == Tone::Ok);

    if confirmed.is_some_and(|fresh| {
        rules::confirms_published_state(fresh, target, REMOTE_NAME, &remote_url)
    }) {
        if !succeeded {
            record(ctx, published(&current, "refreshed"));
        }
        edit(ctx, |draft| {
            if !succeeded {
                draft.warning = Some(rules::RECEIPT_INCOMPLETE.to_string());
            }
            draft.phase = Phase::Complete;
            draft.error = None;
        });
        return Ended::Done;
    }
    if !succeeded {
        let said = ctx.read(|state| state.operations.run_error().map(str::to_string));
        let reason = match (&result, said) {
            (Some(result), _) if !result.message.is_empty() => result.message.clone(),
            (_, Some(said)) if !said.is_empty() => said,
            _ => rules::NO_RECEIPT.to_string(),
        };
        let reason = ctx.read(|state| redact::text(&state.publishing.draft, &reason));
        if result.is_none() {
            record(ctx, failed(&current, &reason));
        }
        edit(ctx, |draft| {
            draft.error = Some(draft.incomplete(&reason));
            draft.phase = Phase::PublicationIncomplete;
        });
        return Ended::Done;
    }
    if fresh.is_some() {
        edit(ctx, |draft| {
            draft.error = Some(draft.incomplete(rules::NOT_CONFIRMED));
            draft.phase = Phase::PublicationIncomplete;
        });
        return Ended::Done;
    }
    edit(ctx, |draft| {
        draft.warning = Some(rules::ROW_NOT_REFRESHED.to_string());
        draft.phase = Phase::Complete;
        draft.error = None;
    });
    Ended::Done
}

/// Create the hosted repository, where that is the next step. Answers its address once it exists
/// and was verified empty; the draft says what happened otherwise.
async fn create(ctx: &Ctx) -> Option<String> {
    let request = ctx.update(|state| {
        let publishing = &mut state.publishing;
        let draft = &publishing.draft;
        if draft.phase != Phase::CreatingHostedRepository {
            return None;
        }
        let description = draft.description.trim();
        let request = CreateHostedRepositoryRequest {
            provider: GITHUB.to_string(),
            host: draft.host.trim().to_string(),
            owner: draft.owner.trim().to_string(),
            name: draft.name.trim().to_string(),
            description: (!description.is_empty()).then(|| description.to_string()),
            visibility: draft.visibility,
            transport: draft.transport,
        };
        // Blocked before it is asked: if no answer ever arrives, it must not be asked again.
        let key = creation_target_key(GITHUB, &request.host, &request.owner, &request.name);
        publishing.unresolved.insert(key.clone());
        Some((request, key))
    });
    let (request, key) = request?;
    let outcome = ctx
        .blocking(move |ports| Ok(create_with(ports, &request)))
        .await;
    let outcome =
        outcome.unwrap_or_else(|problem| HostedRepositoryCreationOutcome::OutcomeUnknown {
            message: rules::creation_unanswered(&problem),
            web_url: None,
        });
    ctx.update(|state| {
        let publishing = &mut state.publishing;
        let resolved = matches!(
            outcome,
            HostedRepositoryCreationOutcome::Created { .. }
                | HostedRepositoryCreationOutcome::NotCreated { .. }
        );
        if resolved {
            publishing.unresolved.remove(&key);
        }
        publishing.edit(|draft| match outcome {
            HostedRepositoryCreationOutcome::Created { receipt } => {
                let address = receipt.remote_url.clone();
                draft.hosted = Some(receipt);
                draft.phase = Phase::Publishing;
                Some(address)
            }
            HostedRepositoryCreationOutcome::NotCreated { message } => {
                draft.phase = Phase::Configure;
                draft.error = Some(message);
                None
            }
            HostedRepositoryCreationOutcome::OutcomeUnknown { message, web_url } => {
                draft.issue = Some(Issue {
                    unknown: true,
                    message,
                    web_url,
                });
                draft.phase = Phase::CreationInspectionRequired;
                None
            }
            HostedRepositoryCreationOutcome::CreatedButNotAttachable { message, web_url } => {
                draft.issue = Some(Issue {
                    unknown: false,
                    message,
                    web_url,
                });
                draft.phase = Phase::CreationInspectionRequired;
                None
            }
        })
    })
}

fn probe_provider(ports: &Ports, host: &str) -> Result<PublishProviderProbe, String> {
    let provider = ports
        .publishing
        .iter()
        .find(|found| found.provider_id() == GITHUB);
    match provider {
        Some(provider) => Ok(provider.probe(host)),
        None => Err(rules::unknown_provider(GITHUB)),
    }
}

fn create_with(
    ports: &Ports,
    request: &CreateHostedRepositoryRequest,
) -> HostedRepositoryCreationOutcome {
    let provider = ports
        .publishing
        .iter()
        .find(|found| found.provider_id() == request.provider);
    match provider {
        Some(provider) => provider.create_hosted_repository(request),
        None => HostedRepositoryCreationOutcome::NotCreated {
            message: rules::unknown_provider(&request.provider),
        },
    }
}

fn edit(ctx: &Ctx, change: impl FnOnce(&mut Draft)) {
    ctx.update(|state| state.publishing.edit(change));
}

fn record(ctx: &Ctx, receipt: Receipt) {
    ctx.update(|state| state.operations.receipts.record(receipt));
    operations::settle_receipts(ctx);
}

fn published(repo: &Repo, seen_in: &str) -> Receipt {
    let mut result = OpResult::new(
        &repo.path,
        &repo.rel,
        Status::Pushed,
        rules::published(&repo.branch, seen_in),
    );
    result.count = 1;
    result.head_oid = repo.head_oid.clone();
    Receipt::from(&result)
}

fn failed(repo: &Repo, message: &str) -> Receipt {
    let mut result = OpResult::new(&repo.path, &repo.rel, Status::Failed, message);
    result.head_oid = repo.head_oid.clone();
    Receipt::from(&result)
}
