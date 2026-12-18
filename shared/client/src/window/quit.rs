//! A request lives until the host gets one answer, independently of any web page.
use crate::api::window::DialogKind;
use crate::dialogs::Dialog;
use crate::features::file_editor;
use crate::store::Ctx;

type Reply = Box<dyn FnOnce(bool) -> bool + Send>;

#[derive(Default)]
pub(crate) struct Quit {
    reply: Option<Reply>,
    asking: Option<u32>,
    waiting: Option<u32>,
    waiting_for_save: bool,
}

pub(crate) fn request(ctx: &Ctx, reply: Reply) {
    if ctx.read(|s| s.quit.reply.is_some() || s.operations.shutdown || crate::dialogs::has_modal(s))
    {
        reply(false);
        return;
    }
    ctx.update(|s| {
        s.dialogs.forget_plans();
        s.quit = Quit {
            reply: Some(reply),
            asking: None,
            waiting: None,
            waiting_for_save: s.file_editor.is_saving(),
        };
    });
}

fn finish(ctx: &Ctx, allow: bool) {
    let reply = ctx.update(|s| std::mem::take(&mut s.quit).reply);
    if let Some(reply) = reply {
        let allowed = allow
            && ctx.read(|s| {
                s.operations.is_idle()
                    && !s.file_editor.is_saving()
                    && !crate::dialogs::has_modal(s)
            });
        if reply(allowed) && allowed {
            ctx.update(|s| s.operations.shutdown = true);
        }
    }
}

pub(crate) fn advance(ctx: &Ctx) {
    if ctx.read(|s| s.quit.reply.is_none()) {
        return;
    }
    if let Some(number) = ctx.read(|s| s.quit.asking) {
        if ctx.read(|s| s.dialogs.number() != Some(number)) {
            finish(ctx, false);
        }
        return;
    }
    let waiting = ctx.read(|s| s.quit.waiting);
    if waiting.is_some() && ctx.read(|s| s.dialogs.number() != waiting) {
        finish(ctx, false);
        return;
    }
    if ctx.read(|s| !s.operations.is_idle() || s.file_editor.is_saving()) {
        if waiting.is_none() && !ctx.read(crate::dialogs::has_modal) {
            let question = gitdash_rules::dialog::waiting_to_quit();
            ctx.update(|s| {
                s.dialogs
                    .open(Dialog::confirm(DialogKind::QuitWaiting, question, |_| {}));
                s.quit.waiting = s.dialogs.number();
            });
        }
        return;
    }
    if waiting.is_some() {
        ctx.update(|s| {
            s.dialogs.close_kind(DialogKind::QuitWaiting);
            s.quit.waiting = None;
        });
    }
    if ctx.read(|s| {
        s.quit.waiting_for_save && (s.file_editor.save_failed() || s.file_editor.is_dirty())
    }) {
        finish(ctx, false);
        file_editor::show_buffer(ctx);
        return;
    }
    if ctx.read(|s| crate::dialogs::has_modal(s)) {
        finish(ctx, false);
        return;
    }
    let Some((confirmation, can_save)) = ctx.read(|s| s.file_editor.quit_prompt()) else {
        finish(ctx, true);
        return;
    };
    let stamp = ctx.read(|s| s.file_editor.stamp());
    let dialog = Dialog::choose(DialogKind::UnsavedFile, confirmation, move |ctx, choice| {
        if ctx.read(|s| {
            s.file_editor.stamp() != stamp || !s.operations.is_idle() || s.file_editor.is_saving()
        }) {
            finish(ctx, false);
        } else if can_save && choice == 0 {
            ctx.update(|s| {
                s.quit.asking = None;
                s.quit.waiting_for_save = true;
            });
            let here = ctx.clone();
            ctx.spawn(async move {
                // advance rechecks this save and the request that is still current.
                file_editor::save(&here, None).await;
            });
        } else {
            // Retain the buffer until delivery succeeds, even for explicit discard.
            finish(ctx, true);
        }
    });
    ctx.update(|s| {
        s.dialogs.open(dialog);
        s.quit.asking = s.dialogs.number();
    });
}
