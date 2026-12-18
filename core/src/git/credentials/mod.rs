//! GitDash's own credential cache, and the configuration that points Git at it.
//!
//! The desktop app and the CLI run the same engine, so authentication has one implementation
//! and one store rather than one per interface. Git reaches it the ordinary way — as a
//! credential helper — which is why this lives under `git/` and depends on the standard
//! library only.
//!
//! ## Why the operating system's helper chain is switched off
//!
//! `config()` sets `credential.helper` to the empty string before naming this binary. That
//! empty value is Git's documented reset: it clears every helper inherited from system,
//! global, and repository configuration, so Git Credential Manager and `gh` are not consulted
//! for GitDash's own operations. GitDash then answers from its own store or not at all.
//!
//! The cost is deliberate and worth stating: a user whose credentials live only in GCM sees
//! every private repository fail until they sign in inside GitDash. That is the trade the
//! "GitDash store only" behaviour makes — the helper writes an actionable sentence to stderr
//! on a miss so the receipt names the account and the way out, rather than leaving Git's
//! "could not read Username" as the last word.
//!
//! Nothing here changes the user's Git configuration. The reset and the helper are injected
//! per spawn through `GIT_CONFIG_KEY_n`, so they apply to the process GitDash started and to
//! nothing else on the machine — a terminal in the same repository still uses GCM.

pub mod folder;
pub mod helper;
mod secret;
pub mod store;

/// Per-spawn configuration that routes Git's credential lookups to this binary.
///
/// Returns nothing when the executable cannot be located. Falling back to the inherited
/// helper chain is the safer failure: it means an unusual installation keeps working the way
/// it did before, instead of every remote operation failing with no helper at all.
pub fn config() -> Vec<(String, String)> {
    let Some(command) = helper_command() else {
        return Vec::new();
    };
    vec![
        // Empty value first: Git's documented way to discard helpers from every outer scope.
        // Without it this helper would be appended to GCM rather than replacing it.
        ("credential.helper".to_string(), String::new()),
        ("credential.helper".to_string(), command),
        // Git omits `path=` unless this is on, and without a path there is no owner to key an
        // account scope by — every account on a host would share one entry.
        ("credential.useHttpPath".to_string(), "true".to_string()),
    ]
}

/// The shell command Git should run, or `None` when this executable cannot be identified.
fn helper_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("!{} --credential", shell_quote(&exe.to_string_lossy())))
}

/// Quote a path for the shell Git runs helpers through.
///
/// Git treats a `!`-prefixed helper as a shell command even on Windows, where it uses its own
/// bundled `sh`. Two things follow: backslashes are escape characters there and have to become
/// forward slashes, which Windows accepts in every API GitDash reaches; and the result needs
/// quoting because the default install path contains a space.
fn shell_quote(path: &str) -> String {
    let forward = path.replace('\\', "/");
    // A single-quoted string in sh ends at the first single quote, so a path containing one
    // has to close, escape, and reopen.
    format!("'{}'", forward.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The empty reset must come first, or this helper is appended to Git Credential Manager
    /// rather than replacing it — and GCM would answer first, silently.
    #[test]
    fn the_reset_comes_before_the_helper() {
        let config = config();
        if config.is_empty() {
            return; // no current_exe in this environment
        }
        let helpers: Vec<_> = config
            .iter()
            .filter(|(key, _)| key == "credential.helper")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(helpers, vec!["", helpers[1]]);
        assert!(helpers[1].starts_with('!') && helpers[1].ends_with(" --credential"));
        assert!(config
            .iter()
            .any(|(key, value)| key == "credential.useHttpPath" && value == "true"));
    }

    /// The default Windows install path has both a space and backslashes, and the `sh` Git
    /// runs helpers through would read those backslashes as escapes.
    #[test]
    fn a_windows_install_path_survives_the_shell_git_runs_helpers_through() {
        assert_eq!(
            shell_quote(r"C:\Program Files\GitDash\gitdash.exe"),
            "'C:/Program Files/GitDash/gitdash.exe'"
        );
        assert_eq!(shell_quote("/home/o'brien/gitdash"), r"'/home/o'\''brien/gitdash'");
    }
}
