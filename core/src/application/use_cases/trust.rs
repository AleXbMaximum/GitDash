//! `--trust`: let Git open one repository that belongs to another user.

use crate::application::execution::batch;
use crate::application::request::Invocation;
use crate::application::targeting;
use crate::features::trust::command as trust;
use crate::support::log::Log;

/// Record the `safe.directory` exception for the single named repository.
///
/// It goes through the ordinary batch executor for its receipt, dry-run and logging, not
/// because it is a batch: the CLI grammar admits exactly one `--repo`, so `targets` holds one
/// entry and the shared shape is what gives this the same receipt every other action returns.
///
/// The dry run is worth more here than elsewhere. What gets written is a line in the user's own
/// global configuration, and `-n` prints that line — the exact path, in Git's spelling — so the
/// confirmation can show what is about to be granted rather than describing it.
pub(crate) fn run(opts: &Invocation, log: &Log) -> i32 {
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(opts, &targets, |repo| {
            match repo.safe_directory_path.is_empty() {
                true => format!(
                    "(dry-run) nothing to trust — no ownership refusal to lift{}",
                    match repo.can_update() {
                        true => String::new(),
                        false => format!(" ({})", repo.skip),
                    }
                ),
                false => format!(
                    "(dry-run) would run: git config --global --add safe.directory {}",
                    repo.safe_directory_path
                ),
            }
        });
    }
    batch::run(opts, log, "trust", &targets, trust::allow, |_| true)
}
