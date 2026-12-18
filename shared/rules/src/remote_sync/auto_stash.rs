//! What turning on auto stash commits the user to.

use crate::dialog::Confirmation;

pub fn question() -> Confirmation {
    Confirmation::one(
        "Turn on auto stash?".to_string(), "With this on, repositories with uncommitted changes run this when pulling:\n\
            stash tracked changes to an exact backup → fast-forward → verified restore\n\n\
            · GitDash first tries to restore both contents and staged state from that exact backup.\n\
            · If only the staged state cannot be reconstructed, it may restore the file contents without staging, keeps the backup, and stops for you to review.\n\
            · If restoration conflicts or cannot be verified, the exact backup is kept; inspect the result and working tree before changing the stash.\n\
            · After a complete restore, GitDash removes the backup atomically only when it is the sole stash entry. If other stashes exist, the backup stays rather than deleting by a position that can race.\n\
            · If the fast-forward itself fails, GitDash attempts the same verified restoration before reporting the result.\n\
            · New and ignored files are never stashed; an incoming path that would replace either is refused before HEAD moves.\n\
            · Background auto-pull never uses this setting; unattended pulls keep dirty trees untouched."
            .to_string(),
        "Turn on",
        false,
    )
}
