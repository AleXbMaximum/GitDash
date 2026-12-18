//! The Git output pane and its one setting.

use crate::api::window::{DialogContent, DialogKind};
use crate::dialogs::{self, Dialog, Reply};
use crate::settings;
use crate::store::{Ctx, State};
use gitdash_rules::git_log;
use serde_json::json;

pub(crate) fn restore(state: &mut State) {
    let on = state.settings.get("tracing").unwrap_or_default();
    state.engine_log.set_tracing(on);
}

/// Every Git command behind the next engine calls is recorded while this is on. It costs a line
/// per Git process, so it is off until asked for, and remembered.
pub(crate) fn set_tracing(ctx: &Ctx, on: bool) {
    ctx.update(|state| state.engine_log.set_tracing(on));
    settings::save(ctx, [("tracing", json!(on))]);
}

/// The pane is only closed, never answered.
pub(crate) fn show(ctx: &Ctx) {
    dialogs::ask(ctx, |_| {
        let content = DialogContent::GitLog {
            words: git_log::words(),
        };
        Some(Dialog::new(DialogKind::GitLog, content, |_, _: Reply| {}))
    });
}

#[cfg(test)]
mod tests {
    use crate::api::git_log::GitLogIntent;
    use crate::store::testing::Rig;

    #[test]
    fn tracing_is_remembered_and_restored() {
        let rig = Rig::new();
        rig.send(GitLogIntent::SetGitTracing { on: true });
        let saved = rig.saved();
        assert_eq!(saved["tracing"], true);
        let again = Rig::with_settings(Some(&saved.to_string()));
        assert!(again.ctx().read(|state| state.engine_log.tracing()));
    }
}
