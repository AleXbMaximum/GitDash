//! Only the actions on the last change list sent to Details can name paths.
//! A new reading invalidates folder actions even if the folder name survived.
use crate::store::Ctx;
use gitdash_rules::change::list::{ChangeFolder, ChangeList, ChangeRow};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Actions {
    next: u32,
    pub(super) can_commit: bool,
    shown: HashMap<u32, Target>,
}

#[derive(Clone)]
struct Target {
    staged: bool,
    paths: Vec<String>,
    discard: Option<String>,
}

impl Actions {
    pub(crate) fn register(
        &mut self,
        staged: bool,
        paths: Vec<String>,
        discard: Option<String>,
    ) -> u32 {
        self.next += 1;
        self.shown.insert(
            self.next,
            Target {
                staged,
                paths,
                discard,
            },
        );
        self.next
    }

    pub(crate) fn bind(&mut self, list: Option<&mut ChangeList>) {
        self.shown.clear();
        self.can_commit = list
            .as_ref()
            .is_some_and(|list| list.commit.blocked.is_none());
        let Some(list) = list else {
            return;
        };
        for section in &mut list.sections {
            section.action = self.register(section.staged, section.paths.clone(), None);
            self.level(
                section.staged,
                section.discardable,
                &mut section.folders,
                &mut section.files,
            );
        }
    }

    fn level(
        &mut self,
        staged: bool,
        discardable: bool,
        folders: &mut [ChangeFolder],
        files: &mut [ChangeRow],
    ) {
        for folder in folders {
            folder.action = self.register(
                staged,
                folder.paths.clone(),
                discardable.then(|| folder.path.clone()),
            );
            self.level(staged, discardable, &mut folder.folders, &mut folder.files);
        }
        for file in files {
            file.action = self.register(
                staged,
                file.paths.clone(),
                discardable.then(|| file.file.clone()),
            );
        }
    }
}

pub(crate) fn perform(ctx: &Ctx, action: u32, discard: bool) {
    let Some(target) = ctx.read(|s| {
        if crate::dialogs::has_modal(s) {
            return None;
        }
        s.details.actions.shown.get(&action).cloned()
    }) else {
        return;
    };
    if discard {
        if let Some(label) = target.discard {
            ctx.spawn(super::discard::request_discard(
                ctx.clone(),
                target.paths,
                label,
            ));
        }
    } else if target.staged {
        ctx.spawn(super::unstage(ctx.clone(), target.paths));
    } else {
        ctx.spawn(super::stage(ctx.clone(), target.paths));
    }
}
