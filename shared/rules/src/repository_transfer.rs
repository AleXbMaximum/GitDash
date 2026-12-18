//! Exporting the repository list, restoring from one, and cloning one repository.
//!
//! These are the only operations that create repositories, and they share one promise: an
//! existing destination is left alone, never overwritten.

use crate::dialog::{Confirmation, Prompt};
use crate::wording;

/// A line of a restore preview or report.
pub struct Line<'a> {
    pub rel: &'a str,
    /// The engine's own reason, for a line it will not restore.
    pub message: &'a str,
}

/// A restore preview the engine answered in full.
pub struct RestorePlan<'a> {
    pub to_clone: &'a [Line<'a>],
    pub already_there: u32,
    /// Lines the engine refuses to place, each with its own reason. The real run skips them and
    /// reports them as failed again; the rest of the list still restores.
    pub refused: &'a [Line<'a>],
}

impl RestorePlan<'_> {
    /// The only result whose report is both successful and leaves nothing to do.
    pub fn is_all_present(&self) -> bool {
        self.to_clone.is_empty() && self.refused.is_empty() && self.already_there > 0
    }
}

pub const NO_PREVIEW_ENTRIES: &str =
    "The restore preview returned no entries, so GitDash cannot tell what would be cloned.";
pub const UNEXPECTED_PREVIEW: &str = "The restore preview returned an unexpected result, so \
                                      GitDash will not offer to clone anything from it.";
pub const WORKSPACE_CHANGED: &str =
    "The workspace changed while choosing a file. Review its repositories and export again.";

pub const EMPTY_WORKSPACE: &str =
    "That workspace holds no repositories, so there is nothing to export.";

/// The question a restore preview asks. Its one action is "Clone them", when there is anything to
/// clone. `closes_itself` is the all-clear report, which gets out of the way after a moment.
pub struct RestoreQuestion {
    pub confirmation: Confirmation,
    pub closes_itself: bool,
}

pub fn restore_question(plan: &RestorePlan<'_>, root: &str) -> RestoreQuestion {
    let all_present = plan.is_all_present();
    let has_candidates = !plan.to_clone.is_empty();
    let title = if all_present {
        format!(
            "Already present — {}",
            wording::repositories(i64::from(plan.already_there))
        )
    } else if has_candidates {
        format!("Clone {} missing repositories?", plan.to_clone.len())
    } else if !plan.refused.is_empty() {
        format!("{} can't be restored", lines(plan.refused.len()))
    } else {
        "Restore preview has no entries".to_string()
    };
    let message = restore_summary(plan, root);
    let confirmation = if has_candidates {
        Confirmation::one(title, message, "Clone them", false)
    } else {
        report(title, message)
    };
    RestoreQuestion {
        confirmation,
        closes_itself: all_present,
    }
}

pub fn restore_failed(message: String) -> Confirmation {
    report("Couldn't preview the repository list".to_string(), message)
}

pub fn restore_report(not_restored: &[Line<'_>]) -> Confirmation {
    report(
        format!("{} not restored", lines(not_restored.len())),
        not_restored_summary("These lines were not restored", not_restored),
    )
}

/// `notes` is what the engine said about writing the file; `None` when it wrote nothing.
pub fn exported(target: &str, notes: Option<&str>, error: Option<&str>) -> Confirmation {
    let title = match notes {
        None => "Couldn't write the list",
        Some(_) => "Repository list exported",
    };
    report(title.to_string(), export_summary(target, notes, error))
}

/// One field, because the destination is decided for you: the first folder, under the name the
/// URL ends with. Anything else would be a second question asked before the first one has been
/// answered, and the row that appears afterwards says where it landed.
pub fn clone_prompt(first_folder: Option<&str>) -> Prompt {
    let into = first_folder.unwrap_or("the scan folder");
    Prompt::one(
        "Clone a repository?".to_string(),
        format!(
            "Clones into {into} under the name the URL ends with. An existing directory is left \
             alone rather than overwritten, and the new repository joins the list when it \
             finishes."
        ),
        "git@github.com:owner/name.git",
        "Clone",
        "",
    )
}

/// Everything that would be cloned, everything refused and everything skipped. Long lists are
/// cut short, but the total is stated plainly — "and 30 more" and "and the rest" are two
/// different sentences.
pub fn restore_summary(plan: &RestorePlan<'_>, root: &str) -> String {
    let mut parts = Vec::new();
    if !plan.to_clone.is_empty() {
        parts.push(format!(
            "These will be cloned into {root}:\n\n{}",
            listed(plan.to_clone, |line| line.rel.to_string())
        ));
    }
    if !plan.refused.is_empty() {
        parts.push(not_restored_summary(
            "These lines will not be restored",
            plan.refused,
        ));
    }
    if plan.already_there > 0 {
        parts.push(if parts.is_empty() {
            format!("Everything in this list is already under {root}. Nothing to do.")
        } else {
            format!(
                "{} already exist and are left completely alone.",
                plan.already_there
            )
        });
    }
    if parts.is_empty() {
        "The restore preview contained no usable entries. Nothing will be cloned.".to_string()
    } else {
        parts.join("\n\n")
    }
}

/// The lines a restore leaves out, each with the engine's own reason. The preview and the report
/// after the real run both say it this way, so the two read as one account.
pub fn not_restored_summary(heading: &str, lines: &[Line<'_>]) -> String {
    format!(
        "{heading}:\n\n{}",
        listed(lines, |line| format!("{} — {}", line.rel, line.message))
    )
}

/// The engine's own words, shown as it wrote them. It already names the file, counts what went
/// into it, and says how many repositories were left out and why; restating that here would be a
/// second copy free to drift. The reasons are the part worth reading: with more than one folder,
/// everything outside the first is left out, which can be most of the tree.
pub fn export_summary(target: &str, notes: Option<&str>, error: Option<&str>) -> String {
    match notes {
        None => error
            .map(str::to_string)
            .unwrap_or_else(|| format!("Nothing was written to {target}.")),
        Some("") => format!("Wrote {target}."),
        Some(notes) => notes.to_string(),
    }
}

const SHOWN: usize = 12;

fn listed(lines: &[Line<'_>], say: impl Fn(&Line<'_>) -> String) -> String {
    let shown: Vec<String> = lines
        .iter()
        .take(SHOWN)
        .map(|line| format!("· {}", say(line)))
        .collect();
    let shown = shown.join("\n");
    if lines.len() > SHOWN {
        format!("{shown}\n· and {} more", lines.len() - SHOWN)
    } else {
        shown
    }
}

fn lines(count: usize) -> String {
    if count == 1 {
        "1 line".to_string()
    } else {
        format!("{count} lines")
    }
}

/// A report: nothing to confirm and nothing to call off, so one button, and it does not say
/// Cancel.
fn report(title: String, message: String) -> Confirmation {
    Confirmation {
        title,
        message,
        actions: Vec::new(),
        no_default: false,
        dismiss: "Close".to_string(),
    }
}
