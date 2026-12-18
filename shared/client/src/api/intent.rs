//! Everything a user interface can ask for.
//!
//! Each capability lists its own beside what it shows, so finding one never needs a search. On the
//! wire they are one flat list told apart by `kind`, and no two may use the same one.

use super::agent_chat::AgentChatIntent;
use super::credentials::CredentialsIntent;
use super::details::DetailsIntent;
use super::file_editor::FileEditorIntent;
use super::git_log::GitLogIntent;
use super::history::BranchIntent;
use super::operations::OperationsIntent;
use super::remote_sync::RemoteSyncIntent;
use super::repository_catalog::CatalogIntent;
use super::repository_filter::FilterIntent;
use super::repository_publishing::PublishingIntent;
use super::repository_transfer::TransferIntent;
use super::repository_trust::TrustIntent;
use super::terminal::TerminalIntent;
use super::window::WindowIntent;
use super::working_tree::DiffPreviewIntent;
use super::workspaces::WorkspacesIntent;
use super::Client;
use crate::store::Ctx;
use serde::Deserialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(untagged)]
pub enum Intent {
    AgentChat(AgentChatIntent),
    Branch(BranchIntent),
    Catalog(CatalogIntent),
    Credentials(CredentialsIntent),
    Details(DetailsIntent),
    DiffPreview(DiffPreviewIntent),
    FileEditor(FileEditorIntent),
    Filter(FilterIntent),
    GitLog(GitLogIntent),
    Operations(OperationsIntent),
    Publishing(PublishingIntent),
    RemoteSync(RemoteSyncIntent),
    Terminal(TerminalIntent),
    Transfer(TransferIntent),
    Trust(TrustIntent),
    Window(WindowIntent),
    Workspaces(WorkspacesIntent),
}

impl Client {
    pub fn send(&self, intent: impl Into<Intent>) {
        let intent = intent.into();
        self.store.post(move |ctx| perform(ctx, intent));
    }
}

pub(crate) fn perform(ctx: &Ctx, intent: Intent) {
    if ctx.read(|state| state.operations.shutdown) {
        return;
    }
    match intent {
        Intent::AgentChat(intent) => intent.perform(ctx),
        Intent::Branch(intent) => intent.perform(ctx),
        Intent::Catalog(intent) => intent.perform(ctx),
        Intent::Credentials(intent) => intent.perform(ctx),
        Intent::Details(intent) => intent.perform(ctx),
        Intent::DiffPreview(intent) => intent.perform(ctx),
        Intent::FileEditor(intent) => intent.perform(ctx),
        Intent::Filter(intent) => intent.perform(ctx),
        Intent::GitLog(intent) => intent.perform(ctx),
        Intent::Operations(intent) => intent.perform(ctx),
        Intent::Publishing(intent) => intent.perform(ctx),
        Intent::RemoteSync(intent) => intent.perform(ctx),
        Intent::Terminal(intent) => intent.perform(ctx),
        Intent::Transfer(intent) => intent.perform(ctx),
        Intent::Trust(intent) => intent.perform(ctx),
        Intent::Window(intent) => intent.perform(ctx),
        Intent::Workspaces(intent) => intent.perform(ctx),
    }
}

impl From<AgentChatIntent> for Intent {
    fn from(intent: AgentChatIntent) -> Self {
        Self::AgentChat(intent)
    }
}

impl From<CatalogIntent> for Intent {
    fn from(intent: CatalogIntent) -> Self {
        Self::Catalog(intent)
    }
}

impl From<CredentialsIntent> for Intent {
    fn from(intent: CredentialsIntent) -> Self {
        Self::Credentials(intent)
    }
}

impl From<DetailsIntent> for Intent {
    fn from(intent: DetailsIntent) -> Self {
        Self::Details(intent)
    }
}

impl From<FilterIntent> for Intent {
    fn from(intent: FilterIntent) -> Self {
        Self::Filter(intent)
    }
}

impl From<GitLogIntent> for Intent {
    fn from(intent: GitLogIntent) -> Self {
        Self::GitLog(intent)
    }
}

impl From<OperationsIntent> for Intent {
    fn from(intent: OperationsIntent) -> Self {
        Self::Operations(intent)
    }
}

impl From<PublishingIntent> for Intent {
    fn from(intent: PublishingIntent) -> Self {
        Self::Publishing(intent)
    }
}

impl From<RemoteSyncIntent> for Intent {
    fn from(intent: RemoteSyncIntent) -> Self {
        Self::RemoteSync(intent)
    }
}

impl From<TerminalIntent> for Intent {
    fn from(intent: TerminalIntent) -> Self {
        Self::Terminal(intent)
    }
}

impl From<WindowIntent> for Intent {
    fn from(intent: WindowIntent) -> Self {
        Self::Window(intent)
    }
}

impl From<FileEditorIntent> for Intent {
    fn from(intent: FileEditorIntent) -> Self {
        Self::FileEditor(intent)
    }
}

impl From<DiffPreviewIntent> for Intent {
    fn from(intent: DiffPreviewIntent) -> Self {
        Self::DiffPreview(intent)
    }
}

impl From<WorkspacesIntent> for Intent {
    fn from(intent: WorkspacesIntent) -> Self {
        Self::Workspaces(intent)
    }
}

impl From<TransferIntent> for Intent {
    fn from(intent: TransferIntent) -> Self {
        Self::Transfer(intent)
    }
}

impl From<TrustIntent> for Intent {
    fn from(intent: TrustIntent) -> Self {
        Self::Trust(intent)
    }
}

impl From<BranchIntent> for Intent {
    fn from(intent: BranchIntent) -> Self {
        Self::Branch(intent)
    }
}
