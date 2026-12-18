//! Which ssh program a network command runs, and when GitDash may add its own options to it.
//!
//! Git picks the program from, in order: the `GIT_SSH_COMMAND` environment variable,
//! `core.sshCommand`, `GIT_SSH`, then plain `ssh`. GitDash's options travel in
//! `GIT_SSH_COMMAND`, which outranks the other three, so setting it unconditionally replaced a
//! per-repository `core.sshCommand="ssh -i ~/.ssh/id_work"` or a Windows
//! `core.sshCommand=C:/Windows/System32/OpenSSH/ssh.exe` with a bare `ssh`. Here the user's
//! choice is resolved first, and the options are appended only when that choice is OpenSSH,
//! which is the only client known to accept them.
//!
//! Dependency direction: standard library only. Reading the configuration is the caller's job,
//! because it means starting git.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// ControlMaster reuses one authenticated connection for every repository sharing a host,
/// which on a tree of thirty GitHub clones is thirty handshakes collapsed into one. It
/// matters most to people whose key lives in hardware — a YubiKey, Secretive, 1Password —
/// where each handshake is a separate touch or prompt.
///
/// Deliberately **not** IdentitiesOnly=yes: that would cut off exactly those agents.
///
/// Appended after the user's own words, and OpenSSH keeps the first value it obtains for an
/// option, so an option the user spelled out wins over the same one here.
const GITDASH_OPTIONS: &str = "-o BatchMode=yes -o ConnectTimeout=10 \
     -o StrictHostKeyChecking=accept-new -o ControlMaster=auto \
     -o ControlPath=~/.ssh/gitdash-%C -o ControlPersist=60";

/// The `git config --get-regexp` pattern for the two keys `Configured` holds.
pub(crate) const CONFIG_KEYS: &str = r"^(core\.sshcommand|ssh\.variant)$";

/// The two configuration values the decision needs, read in one `git config` process.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Configured {
    command: Option<String>,
    variant: Option<String>,
}

impl Configured {
    /// Parse `git config -z --get-regexp` output. The last value wins, as it does for git.
    pub(crate) fn parse(stdout: &str) -> Self {
        let mut configured = Self::default();
        for record in stdout.split('\0') {
            // A key with no `=` in the file prints no newline; git reads it as boolean true,
            // which is no command at all.
            let Some((key, value)) = record.split_once('\n') else {
                continue;
            };
            match key {
                "core.sshcommand" => configured.command = Some(value.to_string()),
                "ssh.variant" => configured.variant = Some(value.to_string()),
                _ => {}
            }
        }
        configured
    }
}

/// Everything git would consult, gathered so the decision itself is a pure function.
pub(crate) struct Sources {
    env_command: Option<String>,
    config_command: Option<String>,
    git_ssh: bool,
    variant: Option<String>,
}

impl Sources {
    pub(crate) fn from_env(configured: &Configured) -> Self {
        Self {
            // A value that is not Unicode is still set, and still outranks the configuration;
            // as an empty string it names no program, so it is left exactly as inherited.
            env_command: match std::env::var("GIT_SSH_COMMAND") {
                Ok(value) => Some(value),
                Err(std::env::VarError::NotUnicode(_)) => Some(String::new()),
                Err(std::env::VarError::NotPresent) => None,
            },
            config_command: configured.command.clone(),
            git_ssh: std::env::var_os("GIT_SSH").is_some(),
            variant: std::env::var("GIT_SSH_VARIANT")
                .ok()
                .or_else(|| configured.variant.clone()),
        }
    }
}

/// The `GIT_SSH_COMMAND` to set, or `None` to set nothing and let git choose as it would
/// without GitDash.
pub(crate) fn effective(sources: &Sources) -> Option<String> {
    let chosen = match (&sources.env_command, &sources.config_command) {
        (Some(command), _) | (None, Some(command)) => command.as_str(),
        // `GIT_SSH` names a bare program with no room for options, and setting the
        // environment variable would replace it.
        (None, None) if sources.git_ssh => return None,
        (None, None) => "ssh",
    };
    is_openssh(chosen, sources.variant.as_deref()).then(|| format!("{chosen} {GITDASH_OPTIONS}"))
}

/// Git's own variant rule: an explicit `GIT_SSH_VARIANT` / `ssh.variant` decides, and `auto`
/// or nothing falls back to the program's name. Git would go on to probe an unrecognised
/// program with `-G`; this does not, so a wrapper whose variant is not declared is left alone.
fn is_openssh(command: &str, variant: Option<&str>) -> bool {
    match variant {
        None | Some("auto") => program_name(command).is_some_and(|name| {
            name.eq_ignore_ascii_case("ssh") || name.eq_ignore_ascii_case("ssh.exe")
        }),
        Some("plink" | "putty" | "tortoiseplink" | "simple") => false,
        Some(_) => true,
    }
}

/// The base name of a command line's first word, split the way git's `split_cmdline` does:
/// single quotes are literal, a backslash escapes the next character elsewhere. `None` when
/// the line is empty or a quote is left open, which git treats as unidentifiable too.
fn program_name(command: &str) -> Option<String> {
    let mut word = String::new();
    let mut quote = None;
    let mut chars = command.trim_start().chars();
    while let Some(c) = chars.next() {
        match quote {
            None if c.is_whitespace() => break,
            None if c == '\'' || c == '"' => quote = Some(c),
            Some(open) if c == open => quote = None,
            _ if c == '\\' && quote != Some('\'') => word.push(chars.next()?),
            _ => word.push(c),
        }
    }
    if quote.is_some() || word.is_empty() {
        return None;
    }
    word.rsplit(['/', '\\']).next().map(str::to_string)
}

type Cache = Mutex<HashMap<PathBuf, Arc<OnceLock<Configured>>>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Cache::default)
}

/// The configuration for `dir`, read at most once per directory in this process.
///
/// One slot per directory rather than one lock around the read, so parallel network workers
/// on different repositories never wait on each other's `git config`.
pub(crate) fn configured_for(dir: &Path, read: impl FnOnce() -> Configured) -> Configured {
    configured_in(cache(), dir, read)
}

fn configured_in(cache: &Cache, dir: &Path, read: impl FnOnce() -> Configured) -> Configured {
    let slot = {
        let mut slots = cache.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(slots.entry(dir.to_path_buf()).or_default())
    };
    slot.get_or_init(read).clone()
}

#[cfg(all(test, unix))]
pub(crate) fn was_resolved(dir: &Path) -> bool {
    cache()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(dir)
        .is_some_and(|slot| slot.get().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(
        env_command: Option<&str>,
        config_command: Option<&str>,
        git_ssh: bool,
        variant: Option<&str>,
    ) -> Sources {
        Sources {
            env_command: env_command.map(str::to_string),
            config_command: config_command.map(str::to_string),
            git_ssh,
            variant: variant.map(str::to_string),
        }
    }

    /// With nothing configured the value must stay byte-for-byte what every git process got
    /// before the user's choice was consulted.
    #[test]
    fn with_nothing_configured_the_default_command_is_unchanged() {
        assert_eq!(
            effective(&sources(None, None, false, None)).as_deref(),
            Some(
                "ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new \
                 -o ControlMaster=auto -o ControlPath=~/.ssh/gitdash-%C -o ControlPersist=60"
            )
        );
    }

    #[test]
    fn the_users_openssh_command_keeps_its_own_words_ahead_of_gitdashs() {
        let work = "ssh -i ~/.ssh/id_work -o IdentitiesOnly=yes";
        assert_eq!(
            effective(&sources(None, Some(work), false, None)),
            Some(format!("{work} {GITDASH_OPTIONS}"))
        );
        let windows = "C:/Windows/System32/OpenSSH/ssh.exe";
        assert_eq!(
            effective(&sources(None, Some(windows), true, None)),
            Some(format!("{windows} {GITDASH_OPTIONS}")),
            "core.sshCommand outranks GIT_SSH"
        );
        assert_eq!(
            effective(&sources(Some("ssh -p 2222"), Some(work), false, None)),
            Some(format!("ssh -p 2222 {GITDASH_OPTIONS}")),
            "the environment variable outranks core.sshCommand"
        );
        let quoted = r#""C:/Program Files/Git/usr/bin/SSH.EXE" -v"#;
        assert_eq!(
            effective(&sources(Some(quoted), None, false, None)),
            Some(format!("{quoted} {GITDASH_OPTIONS}"))
        );
    }

    /// Options plink or a wrapper does not understand would break every transfer, so a
    /// command that is not known to be OpenSSH is passed through untouched.
    #[test]
    fn a_command_that_is_not_openssh_is_left_exactly_as_the_user_set_it() {
        for command in [
            "plink -batch",
            "C:/Program Files/PuTTY/plink.exe",
            "TortoisePlink.exe",
            "/usr/local/bin/my-ssh-wrapper --account work",
            "'ssh",
            "",
        ] {
            assert_eq!(effective(&sources(Some(command), None, false, None)), None);
            assert_eq!(effective(&sources(None, Some(command), false, None)), None);
        }
        assert_eq!(
            effective(&sources(None, None, true, None)),
            None,
            "GIT_SSH alone gets nothing set over it"
        );
    }

    #[test]
    fn a_declared_variant_overrides_the_program_name() {
        let wrapper = "/usr/local/bin/my-ssh-wrapper";
        assert_eq!(
            effective(&sources(None, Some(wrapper), false, Some("ssh"))),
            Some(format!("{wrapper} {GITDASH_OPTIONS}"))
        );
        assert_eq!(
            effective(&sources(None, Some("ssh"), false, Some("plink"))),
            None
        );
        assert_eq!(effective(&sources(None, None, false, Some("simple"))), None);
        assert!(effective(&sources(None, Some("ssh"), false, Some("auto"))).is_some());
    }

    #[test]
    fn git_config_output_is_read_with_the_last_value_winning() {
        let configured = Configured::parse(
            "core.sshcommand\nssh -i one\0ssh.variant\nssh\0core.sshcommand\nssh -i two\0",
        );
        assert_eq!(configured.command.as_deref(), Some("ssh -i two"));
        assert_eq!(configured.variant.as_deref(), Some("ssh"));
        assert_eq!(Configured::parse(""), Configured::default());
        assert_eq!(
            Configured::parse("core.sshcommand\0"),
            Configured::default()
        );
    }

    #[test]
    fn a_directory_is_read_once_however_many_commands_ask() {
        let cache = Cache::default();
        let reads = std::sync::atomic::AtomicUsize::new(0);
        let read = || {
            reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Configured::parse("core.sshcommand\nssh -i key\0")
        };
        let first = configured_in(&cache, Path::new("/a"), read);
        let again = configured_in(&cache, Path::new("/a"), read);
        configured_in(&cache, Path::new("/b"), read);
        assert_eq!(first, again);
        assert_eq!(reads.load(std::sync::atomic::Ordering::Relaxed), 2);
    }
}
