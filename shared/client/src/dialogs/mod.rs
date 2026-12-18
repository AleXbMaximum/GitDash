//! The one dialog that can be open, and whether a plan that just arrived may still open it.
//!
//! A plan is asked for with a press and arrives seconds later. By then the user may be looking at
//! something else, and a plan must neither cover that nor be carried out behind it. So everything
//! that changes what is in front of the user makes the plans on their way out of date.
//!
//! Whoever opens a dialog says what its answer does, and nobody else has to know.

pub(crate) mod plan;
#[cfg(test)]
mod tests;

use crate::api::window::{DialogContent, DialogKind, DialogView};
use crate::store::{Ctx, State};
use gitdash_rules::dialog::{Confirmation, Countdown, Prompt};
use std::any::Any;

/// What an answer does. `T` is what this dialog is answered with.
type OnAnswer<T> = Box<dyn FnOnce(&Ctx, T)>;

/// What a simple question is answered with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reply {
    /// The lines of text it asked for, in the order of its fields.
    pub(crate) texts: Vec<String>,
    /// The place of the action chosen among the dialog's peers.
    pub(crate) choice: u32,
}

pub(crate) struct Dialog {
    kind: DialogKind,
    content: DialogContent,
    /// Its answer starts an operation, so it waits while something runs or the list is read.
    when_free: bool,
    countdown: Option<Countdown>,
    /// An `OnAnswer<T>`.
    on_answer: Box<dyn Any>,
}

impl Dialog {
    /// A dialog that is answered with a `T`, given to [`answer`] by an intent of its own.
    pub(crate) fn new<T: 'static>(
        kind: DialogKind,
        content: DialogContent,
        on_answer: impl FnOnce(&Ctx, T) + 'static,
    ) -> Self {
        let on_answer: OnAnswer<T> = Box::new(on_answer);
        Self {
            kind,
            content,
            when_free: false,
            countdown: None,
            on_answer: Box::new(on_answer),
        }
    }

    pub(crate) fn confirm(
        kind: DialogKind,
        confirmation: Confirmation,
        on_answer: impl FnOnce(&Ctx) + 'static,
    ) -> Self {
        Self::choose(kind, confirmation, |ctx, _| on_answer(ctx))
    }

    /// A confirmation with several actions, answered with the place of the one chosen.
    pub(crate) fn choose(
        kind: DialogKind,
        confirmation: Confirmation,
        on_answer: impl FnOnce(&Ctx, u32) + 'static,
    ) -> Self {
        let actions = confirmation.actions.len() as u32;
        let content = DialogContent::Confirm { confirmation };
        Self::new(kind, content, move |ctx, reply: Reply| {
            if reply.choice < actions {
                on_answer(ctx, reply.choice);
            }
        })
    }

    /// Answered with one trimmed line per field and the place of the action pressed. An answer
    /// that leaves a required field empty or presses a disabled action does nothing.
    pub(crate) fn prompt(
        kind: DialogKind,
        prompt: Prompt,
        on_answer: impl FnOnce(&Ctx, Vec<String>, u32) + 'static,
    ) -> Self {
        let required: Vec<bool> = prompt.fields.iter().map(|field| field.required).collect();
        let allowed: Vec<bool> = prompt
            .actions
            .iter()
            .map(|action| !action.disabled)
            .collect();
        let content = DialogContent::Prompt { prompt };
        Self::new(kind, content, move |ctx, reply: Reply| {
            let mut texts = reply.texts.into_iter();
            let lines: Vec<String> = required
                .iter()
                .map(|_| texts.next().unwrap_or_default().trim().to_string())
                .collect();
            let filled = required
                .iter()
                .zip(&lines)
                .all(|(required, line)| !required || !line.is_empty());
            let pressable = allowed.get(reply.choice as usize) == Some(&true);
            if filled && pressable {
                on_answer(ctx, lines, reply.choice);
            }
        })
    }

    /// Its answer starts an operation. Until nothing else runs it is drawn waiting, and an answer
    /// given meanwhile leaves it open.
    pub(crate) fn when_free(mut self) -> Self {
        self.when_free = true;
        self
    }

    /// It ends by itself unless the user does something first. Whoever draws it counts, because
    /// only there is known whether it is on top and whether any input came; what arrives here is an
    /// ordinary answer or an ordinary closing.
    pub(crate) fn ending(mut self, countdown: Countdown) -> Self {
        self.countdown = Some(countdown);
        self
    }
}

#[derive(Default)]
pub(crate) struct Dialogs {
    open: Option<Open>,
    last_number: u32,
    last_plan: u32,
    /// Whether the open dialog was last sent as ready.
    told_ready: bool,
    changed: bool,
}

struct Open {
    number: u32,
    attempt: u32,
    dialog: Dialog,
}

impl Dialogs {
    pub(crate) fn number(&self) -> Option<u32> {
        self.open.as_ref().map(|open| open.number)
    }

    fn show(&mut self, dialog: Dialog) {
        self.last_number += 1;
        self.open = Some(Open {
            number: self.last_number,
            attempt: 0,
            dialog,
        });
        self.forget_plans();
        self.changed = true;
    }

    /// Close the one opening this names. A confirmed action can have put another in its place.
    fn close(&mut self, number: u32) -> Option<Dialog> {
        self.close_if(number, true)
    }

    /// The same for an answer, which a dialog that has to wait for a free moment does not take
    /// before then. Such a dialog can be answered again.
    fn close_if(&mut self, number: u32, free: bool) -> Option<Dialog> {
        let open = self.open.as_mut().filter(|open| open.number == number)?;
        self.changed = true;
        if open.dialog.when_free && !free {
            open.attempt += 1;
            return None;
        }
        self.forget_plans();
        self.open.take().map(|open| open.dialog)
    }

    pub(crate) fn matches(&self, number: u32, attempt: u32) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| (o.number, o.attempt) == (number, attempt))
    }

    /// What is asking, if anything is.
    pub(crate) fn open_kind(&self) -> Option<DialogKind> {
        self.open.as_ref().map(|open| open.dialog.kind)
    }

    /// Open a dialog from inside a turn that already holds the state.
    pub(crate) fn open(&mut self, dialog: Dialog) {
        self.show(dialog);
    }

    /// Close the open dialog if it is of this kind, as when what it is about has gone.
    pub(crate) fn close_kind(&mut self, kind: DialogKind) {
        if self.open.as_ref().is_some_and(|open| open.dialog.kind == kind) {
            self.open = None;
            self.forget_plans();
            self.changed = true;
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn begin_plan(&mut self) -> u32 {
        self.last_plan += 1;
        self.last_plan
    }

    pub(crate) fn is_current(&self, plan: u32) -> bool {
        plan == self.last_plan
    }

    /// What the user is looking at has changed.
    pub(crate) fn forget_plans(&mut self) {
        self.last_plan += 1;
    }

    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    /// The open dialog, where that or whether it may be answered has changed.
    pub(crate) fn take_view(&mut self, free: bool) -> Option<Option<DialogView>> {
        let ready = self
            .open
            .as_ref()
            .is_none_or(|open| free || !open.dialog.when_free);
        if let Some(open) = self.open.as_mut().filter(|_| !ready) {
            // For good: whoever drew it may have been holding it, and would start it afresh.
            open.dialog.countdown = None;
        }
        let changed = std::mem::take(&mut self.changed) || ready != self.told_ready;
        self.told_ready = ready;
        changed.then(|| {
            self.open.as_ref().map(|open| {
                use gitdash_rules::dialog::CountdownEnd;
                let default_choice = if ready {
                    match &open.dialog.content {
                        DialogContent::Confirm { confirmation } => confirmation.default_choice(),
                        DialogContent::Prompt { prompt } => prompt.default_choice(),
                        DialogContent::Plan { plan } if plan.action.is_some() => Some(0),
                        _ => None,
                    }
                } else {
                    None
                };
                let countdown = open.dialog.countdown.clone().filter(|timer| {
                    ready
                        && match timer.then {
                            CountdownEnd::Act => default_choice.is_some(),
                            CountdownEnd::Close => match &open.dialog.content {
                                DialogContent::Confirm { confirmation } => {
                                    confirmation.actions.is_empty()
                                }
                                DialogContent::Plan { plan } => plan.action.is_none(),
                                _ => false,
                            },
                        }
                });
                DialogView {
                    default_choice,
                    number: open.number,
                    attempt: open.attempt,
                    kind: open.dialog.kind,
                    content: open.dialog.content.clone(),
                    countdown,
                    ready,
                }
            })
        })
    }
}

/// Open a dialog in place of whatever is open, unless there turns out to be nothing to ask.
pub(crate) fn ask(ctx: &Ctx, question: impl FnOnce(&State) -> Option<Dialog>) {
    ctx.update(|state| {
        if let Some(dialog) = question(state) {
            state.dialogs.show(dialog);
        }
    });
}

pub(crate) fn close(ctx: &Ctx, number: u32) {
    ctx.update(|state| state.dialogs.close(number));
}

/// Close the open dialog when it is of this kind. A report that nobody answers closes this way.
pub(crate) fn close_if_open(ctx: &Ctx, kind: DialogKind) {
    ctx.update(|state| {
        let number = state.dialogs.open.as_ref().map(|open| open.number);
        if let Some(number) = number.filter(|_| state.dialogs.open_kind() == Some(kind)) {
            state.dialogs.close(number);
        }
    });
}

/// Close the dialog and do what its answer does. One that waits for a free moment stays open when
/// answered before it.
pub(crate) fn answer<T: 'static>(ctx: &Ctx, number: u32, answer: T) {
    let dialog = ctx.update(|state| {
        let free = is_free(state);
        state.dialogs.close_if(number, free)
    });
    let Some(dialog) = dialog else {
        return;
    };
    match dialog.on_answer.downcast::<OnAnswer<T>>() {
        Ok(on_answer) => on_answer(ctx, answer),
        Err(_) => debug_assert!(false, "{:?} is answered with something else", dialog.kind),
    }
}

/// Nothing runs and the list is not being read, so a routine plan may be carried out now and a
/// dialog that starts an operation may be answered.
pub(crate) fn is_free(state: &State) -> bool {
    !state.catalog.is_scanning() && state.operations.is_idle()
}

/// Either sort of modal owns the window until answered.
pub(crate) fn has_modal(state: &State) -> bool {
    state.dialogs.is_open() || state.credentials.signing_in()
}
