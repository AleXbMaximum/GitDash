//! Platform shell selection and working-directory setup.

#[cfg(windows)]
use crate::platform::process;
use portable_pty::CommandBuilder;
use std::path::Path;

pub(super) fn command() -> CommandBuilder {
    #[cfg(windows)]
    {
        for executable in ["pwsh.exe", "powershell.exe"] {
            if process::which(executable).is_some() {
                return CommandBuilder::new(executable);
            }
        }
        CommandBuilder::new("cmd.exe")
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let mut command = CommandBuilder::new(shell);
        command.arg("-l");
        command.arg("-i");
        command
    }
}

/// A program started from the Dock or Explorer inherits no locale, and a terminal without one
/// takes every byte above ASCII for a separate character, which breaks wide ones. A locale the
/// user set is theirs, whichever of the three variables carries it.
pub(super) fn set_utf8_locale(command: &mut CommandBuilder) {
    let set = |name: &str| command.get_env(name).is_some_and(|value| !value.is_empty());
    if let Some(locale) = utf8_locale(set("LC_ALL") || set("LC_CTYPE") || set("LANG")) {
        command.env("LANG", locale);
    }
}

pub(super) fn utf8_locale(already_set: bool) -> Option<&'static str> {
    if already_set || cfg!(windows) {
        return None;
    }
    Some(if cfg!(target_os = "macos") {
        "en_US.UTF-8"
    } else {
        "C.UTF-8"
    })
}

pub(super) fn set_working_directory(command: &mut CommandBuilder, directory: &Path) {
    command.cwd(directory);
    #[cfg(unix)]
    command.env("PWD", directory);
}
