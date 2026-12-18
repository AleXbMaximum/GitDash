//! Path validation and platform command construction for interactive provider CLIs.

use super::shell::{set_utf8_locale, set_working_directory};
use crate::platform::process;
use portable_pty::CommandBuilder;
#[cfg(windows)]
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub(super) fn absolute_from_process(path: PathBuf, label: &str) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err(format!("The {label} path is empty"));
    }
    if path.is_absolute() {
        return Ok(path);
    }
    let resolved = std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .map_err(|error| format!("Couldn't resolve the {label} path: {error}"))?;
    if resolved.is_absolute() {
        Ok(resolved)
    } else {
        Err(format!("The {label} path could not be made absolute"))
    }
}

pub(super) fn validate_paths(repo: &Path, executable: &Path) -> Result<(), String> {
    if !repo.is_dir() {
        return Err(format!(
            "The repository path is not a directory: {}",
            repo.display()
        ));
    }
    if !executable.is_file() {
        return Err(format!(
            "The native CLI executable is not a file: {}",
            executable.display()
        ));
    }
    Ok(())
}

pub(super) fn paths(repo: &str, executable: &Path) -> Result<(PathBuf, PathBuf), String> {
    let repo = absolute_from_process(PathBuf::from(process::native(repo)), "repository")?;
    let executable = absolute_from_process(executable.to_path_buf(), "native CLI executable")?;
    validate_paths(&repo, &executable)?;
    Ok((repo, executable))
}

#[cfg(windows)]
pub(super) const POWERSHELL_NATIVE_CLI_SCRIPT: &str = "$exe = $env:GITDASH_NATIVE_CLI_EXE; \
    Remove-Item Env:GITDASH_NATIVE_CLI_EXE -ErrorAction SilentlyContinue; \
    & $exe; exit $LASTEXITCODE";

#[cfg(windows)]
fn windows_env_path(variable: &str, tail: &str) -> Option<PathBuf> {
    std::env::var_os(variable).map(|value| PathBuf::from(value).join(tail))
}

#[cfg(windows)]
fn find_powershell() -> Option<PathBuf> {
    windows_env_path("ProgramFiles", r"PowerShell\7\pwsh.exe")
        .filter(|path| path.is_file())
        .or_else(|| process::which("pwsh.exe"))
        .or_else(|| process::which("powershell.exe"))
        .or_else(|| {
            windows_env_path(
                "SystemRoot",
                r"System32\WindowsPowerShell\v1.0\powershell.exe",
            )
            .filter(|path| path.is_file())
        })
}

#[cfg(windows)]
pub(super) fn powershell_command(shell: &Path, executable: &Path) -> CommandBuilder {
    let mut wrapper = CommandBuilder::new(shell);
    wrapper.args([
        "-NoLogo",
        "-NoProfile",
        "-Command",
        POWERSHELL_NATIVE_CLI_SCRIPT,
    ]);
    wrapper.env("GITDASH_NATIVE_CLI_EXE", executable);
    wrapper
}

pub(super) fn command(repo: &Path, executable: &Path) -> Result<CommandBuilder, String> {
    #[cfg(windows)]
    let mut command = {
        let extension = executable.extension().and_then(OsStr::to_str);
        if extension.is_some_and(|extension| {
            extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
        }) {
            let shell = find_powershell().ok_or("Couldn't find PowerShell")?;
            let shell = absolute_from_process(shell, "PowerShell executable")?;
            powershell_command(&shell, executable)
        } else {
            CommandBuilder::new(executable)
        }
    };
    #[cfg(not(windows))]
    let mut command = CommandBuilder::new(executable);

    set_working_directory(&mut command, repo);
    command.env("TERM", "xterm-256color");
    set_utf8_locale(&mut command);
    if let Some(path) = process::augmented_path() {
        command.env("PATH", path);
    }
    Ok(command)
}
