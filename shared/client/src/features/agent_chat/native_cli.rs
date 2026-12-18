//! Starting a provider's own interactive CLI in a repository's terminal.
//!
//! It runs outside the Agent pane's tiers, under the CLI's own permissions, so it starts only
//! from a confirmation that says so, and holds the repository against Agent-pane turns from the
//! moment that confirmation is answered until the process ends.

use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::ports::terminal::NativeCliSeat;
use crate::store::router::{self, FollowUp};
use crate::store::Ctx;
use gitdash_rules::agent_chat::native_cli;
use std::sync::Arc;

/// Ask before running `provider`'s CLI in the repository.
pub(crate) fn chat_with(ctx: &Ctx, path: &str, provider: &str) {
    let (path, provider) = (path.to_string(), provider.to_string());
    dialogs::ask(ctx, move |state| {
        if state.agent_chat.launching {
            return None;
        }
        let repo = state.catalog.repo(&path)?;
        let (caps, _) = state.agent_chat.interactive(&provider)?;
        let confirmation = native_cli::confirm(&caps, &repo.path, &repo.rel);
        Some(Dialog::confirm(
            DialogKind::NativeCli,
            confirmation,
            move |ctx| ctx.spawn(launch(ctx.clone(), path, provider)),
        ))
    });
}

async fn launch(ctx: Ctx, path: String, provider: String) {
    let Some((caps, config, occupancy)) = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        if chat.launching {
            return None;
        }
        let (caps, config) = chat.interactive(&provider)?;
        chat.launching = true;
        Some((caps, config, chat.occupancy.clone()))
    }) else {
        return;
    };
    let label = caps.label.clone();
    let status = native_cli::launching(&label, &path);
    dialogs::ask(&ctx, move |_| {
        Some(Dialog::confirm(
            DialogKind::NativeCliLaunching,
            status,
            |_| {},
        ))
    });
    let repo = path.clone();
    let queued = ctx
        .blocking(move |ports| {
            let adapter = ports.agents.lookup(&caps.id)?;
            let caps = adapter.caps();
            if !caps.interactive_cli {
                return Err(native_cli::not_interactive(&caps.label));
            }
            let executable = adapter.interactive_executable(&config)?;
            let seat: Arc<dyn NativeCliSeat> = Arc::new(occupancy.seat_native_cli(
                &repo,
                caps.label.clone(),
                &*ports.assistant_locks,
            )?);
            let mount = ports.terminal.queue_native_cli(
                repo,
                caps.id.clone(),
                caps.label,
                executable,
                seat,
            )?;
            Ok((caps.id, mount))
        })
        .await;
    ctx.update(|state| state.agent_chat.launching = false);
    match queued {
        Ok((provider, mount)) => {
            dialogs::close_if_open(&ctx, DialogKind::NativeCliLaunching);
            let started = FollowUp::NativeCliStarted {
                mount,
                path,
                provider,
                label,
            };
            router::follow(&ctx, started).await;
        }
        // Over the status, or where it was hidden; never over a dialog opened meanwhile.
        Err(error) => dialogs::ask(&ctx, |state| {
            let open = state.dialogs.open_kind();
            let clear = open.is_none() || open == Some(DialogKind::NativeCliLaunching);
            clear.then(|| {
                let report = native_cli::failed(&label, &error);
                Dialog::confirm(DialogKind::NativeCliError, report, |_| {})
            })
        }),
    }
}
