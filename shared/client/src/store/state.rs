//! Everything the client knows, one field per owner.

use super::derived::Derived;
use crate::api::patch::Change;
use crate::dialogs::Dialogs;
use crate::engine::EngineLog;
use crate::features::agent_chat::{self, AgentChat};
use crate::features::credentials::Credentials;
use crate::features::git_log;
use crate::features::history::{self, History};
use crate::features::remote_sync::{self, RemoteSync};
use crate::features::repository_catalog::{self, Catalog};
use crate::features::repository_filter::{self, Filter};
use crate::features::file_editor::FileEditor;
use crate::features::working_tree::WorkingTree;
use crate::features::repository_publishing::Publishing;
use crate::features::stashes::{self, Stashes};
use crate::features::terminal::Terminal;
use crate::features::workspaces::{self, Workspaces};
use crate::features::worktrees::{self, Worktrees};
use crate::operations::Operations;
use crate::settings::Settings;
use crate::window::details::Details;
use crate::window::{self, Window};
use gitdash_core::Repo;
use gitdash_rules::time::Now;

#[derive(Default)]
pub(crate) struct State {
    pub(crate) operations: Operations,
    pub(crate) engine_log: EngineLog,
    pub(crate) settings: Settings,
    pub(crate) catalog: Catalog,
    pub(crate) filter: Filter,
    pub(crate) workspaces: Workspaces,
    pub(crate) remote_sync: RemoteSync,
    pub(crate) agent_chat: AgentChat,
    pub(crate) terminal: Terminal,
    pub(crate) credentials: Credentials,
    pub(crate) publishing: Publishing,
    pub(crate) details: Details,
    pub(crate) history: History,
    pub(crate) stashes: Stashes,
    pub(crate) worktrees: Worktrees,
    pub(crate) working_tree: WorkingTree,
    pub(crate) file_editor: FileEditor,
    pub(crate) dialogs: Dialogs,
    pub(crate) window: Window,
    pub(crate) quit: window::quit::Quit,
    pub(super) derived: Derived,
    complete: bool,
}

impl State {
    /// Take what the settings say, once they have been read.
    pub(crate) fn restore(&mut self, default_folder: &str) {
        repository_catalog::restore(self, default_folder);
        repository_filter::restore(self);
        workspaces::restore(self);
        remote_sync::restore(self);
        git_log::restore(self);
        agent_chat::restore(self);
        window::restore(self);
    }

    /// A repository as the user sees it, which in Details can be newer than in the list. One can
    /// also leave the list while it is open there, and its buttons still work.
    pub(crate) fn repo(&self, path: &str) -> Option<Repo> {
        let listed = || self.catalog.repo(path).map(|repo| Repo::clone(repo));
        self.details.repo(path).or_else(listed)
    }

    /// An interface has started in place of another. Nobody is there who asked for the plan that is
    /// on its way, and a routine one would be carried out. Whatever already runs carries on: its
    /// lease is its own, not the interface's.
    pub(crate) fn attach(&mut self) {
        self.dialogs.forget_plans();
        self.touch_all();
    }

    /// Send everything again, for an interface that has just started.
    fn touch_all(&mut self) {
        self.complete = true;
        self.derived.forget_told();
        self.operations.touch_all();
        self.engine_log.touch_all();
        self.catalog.touch_all();
        self.remote_sync.checks.touch();
        self.details.touch_all();
        self.history.touch();
        self.stashes.touch();
        self.worktrees.touch();
        self.agent_chat.touch_all();
        self.terminal.touch_all();
        self.dialogs.touch();
        self.credentials.touch();
        self.publishing.touch();
        self.window.touch();
        self.working_tree.touch();
        self.working_tree.previews.touch_all();
        self.file_editor.touch_all();
    }

    /// What changed since the last patch, and whether that is everything there is.
    pub(super) fn take_changes(&mut self, now: &Now) -> (bool, Vec<Change>) {
        let free = crate::dialogs::is_free(self);
        let mut changes = self.derive(now);
        changes.extend(history::take_changes(self, now));
        changes.extend(stashes::take_change(self, now));
        changes.extend(worktrees::take_change(self));
        let platform = crate::ports::desktop::DesktopEnvironment::current().platform;
        let open = self.details.shown();
        changes.extend(self.agent_chat.take_changes(open, platform));
        changes.extend(self.terminal.take_changes(open));
        let checks = self.remote_sync.checks.take_view(self.catalog.repos());
        changes.extend(checks.map(|view| Change::RemoteChecks { view }));
        changes.extend(self.operations.take_changes(free));
        changes.extend(self.engine_log.take_change());
        changes.extend(self.engine_log.take_tracing_change());
        let dialog = self.dialogs.take_view(free);
        changes.extend(dialog.map(|view| Change::Dialog { view }));
        let sign_in = self.credentials.take_view();
        changes.extend(sign_in.map(|view| Change::SignIn { view }));
        let window = self.window.take_view();
        changes.extend(window.map(|view| Change::Window { view }));
        let working_tree = self.working_tree.take_view();
        changes.extend(working_tree.map(|view| Change::WorkingTree { view }));
        let previews = self.working_tree.previews.take_change(&self.catalog);
        changes.extend(previews.map(|(changed, removed)| Change::DiffPreviews { changed, removed }));
        let open = self.details.shown().map(|repo| repo.path.as_str());
        let file_editor = self.file_editor.take_view(open);
        changes.extend(file_editor.map(|view| Change::FileEditor { view }));
        let file_text = self.file_editor.take_text();
        changes.extend(file_text.map(|text| Change::FileText { text }));
        (std::mem::take(&mut self.complete), changes)
    }
}
