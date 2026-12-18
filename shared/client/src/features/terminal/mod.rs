//! The terminal in Details: the user's own shell, or a provider's CLI they chose to run there.
//!
//! Its bytes never pass through here. They go from the terminal adapter to the window that draws
//! them; what is kept here is which session each repository has, and when the window has to
//! start drawing a new one.

#[cfg(test)]
mod tests;

use crate::api::patch::Change;
use crate::api::terminal::TerminalView;
use crate::ports::terminal::TerminalHandle;
use crate::store::Ctx;
use gitdash_core::Repo;
use gitdash_rules::terminal::TerminalWording;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Terminal {
    /// Goes up whenever a repository's session is replaced, so the window attaches afresh.
    mounts: HashMap<String, u32>,
    /// The provider whose CLI each repository's session runs, where one does.
    native: HashMap<String, NativeSession>,
    told: Option<Option<TerminalView>>,
}

#[derive(Clone)]
struct NativeSession {
    provider: String,
    label: String,
}

impl Terminal {
    fn mount(&self, path: &str) -> u32 {
        self.mounts.get(path).copied().unwrap_or_default()
    }

    fn install(&mut self, path: String, mount: u32, native: Option<NativeSession>) {
        if mount <= self.mount(&path) {
            return;
        }
        self.mounts.insert(path.clone(), mount);
        if let Some(native) = native {
            self.native.insert(path, native);
        } else {
            self.native.remove(&path);
        }
    }

    pub(crate) fn touch_all(&mut self) {
        self.told = None;
    }

    pub(crate) fn take_changes(&mut self, open: Option<&Repo>) -> Option<Change> {
        let view = open.map(|repo| {
            let native = self.native.get(&repo.path);
            TerminalView {
                path: repo.path.clone(),
                mount: self.mount(&repo.path),
                can_reconnect: native.is_some(),
                native_cli: native.map(|session| session.provider.clone()),
                wording: TerminalWording::of(
                    native.map(|session| session.label.as_str()),
                    &repo.rel,
                ),
            }
        });
        if self.told.as_ref() == Some(&view) {
            return None;
        }
        self.told = Some(view.clone());
        Some(Change::Terminal { view })
    }
}

/// A provider's CLI was queued for the repository: its terminal is to start it.
pub(crate) fn native_cli_started(
    ctx: &Ctx,
    path: String,
    provider: String,
    label: String,
    mount: u32,
) {
    ctx.update(|s| {
        s.terminal
            .install(path, mount, Some(NativeSession { provider, label }))
    });
}

/// Retry a native launch through its original permission prompt. Returning to
/// the retained process always requires a separate user action.
pub(crate) fn retry(ctx: &Ctx, path: String, mount: u32, reconnect: bool) {
    let Some(native) = ctx.read(|s| {
        let (_, repo) = s.details.opened()?;
        (repo.path == path && s.terminal.mount(&path) == mount && !crate::dialogs::has_modal(s))
            .then(|| s.terminal.native.get(&path).cloned())
    }) else {
        return;
    };
    if let Some(session) = native.filter(|_| !reconnect) {
        crate::store::router::retry_native(ctx, &path, &session.provider);
        return;
    }
    let here = ctx.clone();
    ctx.spawn(async move {
        let repo = path.clone();
        if let Ok(Some(restored)) = here
            .blocking(move |p| Ok(p.terminal.recover(&repo, mount)))
            .await
        {
            let native = restored
                .native
                .map(|(provider, label)| NativeSession { provider, label });
            here.update(|s| s.terminal.install(path, restored.number, native));
        }
    });
}

/// End the repository's session. The next time its tab is opened, a new shell starts.
pub(crate) async fn end(ctx: Ctx, handle: TerminalHandle, mount: u32) {
    if ctx.read(|s| s.terminal.mount(&handle.repo) != mount) {
        return;
    }
    let path = handle.repo.clone();
    let closed = ctx
        .blocking(move |ports| Ok(ports.terminal.close(&handle)))
        .await;
    ctx.update(|state| {
        let terminal = &mut state.terminal;
        if closed != Ok(true) || terminal.mount(&path) != mount {
            return;
        }
        terminal.install(path, mount + 1, None);
    });
}
