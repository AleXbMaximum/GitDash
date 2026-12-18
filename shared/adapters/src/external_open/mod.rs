//! Opening a repository in an external program.
//!
//! Whether something is installed has to be **asked first**: if it is not, the entry point
//! is disabled rather than leaving the user clicking on nothing. So each program splits into
//! two halves, "can it be found" and "open it".
//!
//! All three "can it be found" implementations work through the conventional installation
//! locations one by one, plus PATH. The Windows list is ordered so that a per-user install
//! beats a system-wide one — when both are present, the user's copy is the one they use
//! every day. The macOS list checks ~/Applications as well as /Applications, because a Mac
//! without administrator rights installs there and nowhere else.

use crate::platform::process::{native, no_window, which};
use gitdash_client::ports::external_open::ExternalOpenPort;
#[cfg(any(windows, test))]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Join a directory named by an environment variable with a tail. Gated to the platforms
/// that have one to read — Linux finds everything on PATH and would only build a dead-code
/// warning, and a warning nobody can act on is one everybody learns to scroll past.
#[cfg(any(windows, target_os = "macos"))]
fn env_path(var: &str, tail: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(|v| PathBuf::from(v).join(tail))
}

/// Where a Mac keeps applications. /Applications needs administrator rights to write to, so
/// a managed machine — and anything installed by a per-user updater — lands in ~/Applications
/// instead; checking only the first is why this used to report "not installed" to people
/// looking straight at the icon in their Dock.
#[cfg(target_os = "macos")]
fn app_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = env_path("HOME", "Applications") {
        roots.push(home);
    }
    roots.push(PathBuf::from("/System/Applications"));
    roots.push(PathBuf::from("/System/Applications/Utilities"));
    roots
}

/// The first of these bundles that exists under any application root
#[cfg(target_os = "macos")]
fn find_bundle(names: &[&str]) -> Option<PathBuf> {
    let roots = app_roots();
    names.iter().find_map(|name| {
        roots
            .iter()
            .map(|root| root.join(name))
            .find(|p| p.exists())
    })
}

#[cfg(windows)]
fn find_editor() -> Option<PathBuf> {
    let candidates = [
        env_path("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
        env_path(
            "LOCALAPPDATA",
            r"Programs\Microsoft VS Code Insiders\Code - Insiders.exe",
        ),
        env_path("ProgramFiles", r"Microsoft VS Code\Code.exe"),
        env_path(
            "ProgramFiles",
            r"Microsoft VS Code Insiders\Code - Insiders.exe",
        ),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
        // Installed elsewhere, code.cmd on PATH is the backstop
        .or_else(|| {
            which("code.cmd").map(|shim| {
                shim_target(&shim)
                    .filter(|target| target.is_file())
                    .unwrap_or(shim)
            })
        })
        .or_else(|| which("code.exe"))
}

/// The `Code.exe` that VS Code's `bin\code.cmd` shim starts, so the editor can be launched
/// without a batch file in between.
#[cfg(any(windows, test))]
fn shim_target(shim: &Path) -> Option<PathBuf> {
    let named = |path: &Path, name: &str| {
        path.file_name()
            .is_some_and(|file| file.eq_ignore_ascii_case(name))
    };
    let bin = shim.parent().filter(|_| named(shim, "code.cmd"))?;
    let install = bin.parent().filter(|_| named(bin, "bin"))?;
    Some(install.join("Code.exe"))
}

/// The editor started directly on `path`, never through `cmd.exe /C`.
///
/// cmd re-parses its whole command line, so a file name holding `&`, `|`, `%VAR%`, `,` or `;`
/// would run as a command. A `.cmd` editor is instead given to std as the program itself,
/// whose batch-file quoting escapes the argument and refuses one it cannot escape.
#[cfg(any(windows, test))]
fn editor_command(exe: &Path, path: &str) -> Command {
    let mut command = Command::new(exe);
    command.arg(path);
    command
}

/// Windows Terminal opens `dir` in a new tab; anything else is a PowerShell started there.
///
/// Neither receives the directory as text it will parse: `wt` splits its command line into
/// separate commands at every unescaped `;`, and `powershell -Command` runs its arguments as
/// script source, so a folder name could otherwise run commands.
#[cfg(any(windows, test))]
fn terminal_command(exe: &Path, dir: &str) -> Command {
    let mut command = Command::new(exe);
    let is_windows_terminal = exe
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("wt.exe"));
    if is_windows_terminal {
        command.arg("-d").arg(dir.replace(';', "\\;"));
    } else {
        // -NoExit keeps the shell open; its working directory is where it stays.
        command.arg("-NoExit").current_dir(dir);
    }
    command
}

/// VSCode first, because that is what this button meant for its whole life on Windows — but
/// a Mac is as likely to have Cursor or Zed, and refusing to see them left the entry point
/// greyed out with no way to find out why.
#[cfg(target_os = "macos")]
fn find_editor() -> Option<PathBuf> {
    find_bundle(&[
        "Visual Studio Code.app",
        "Visual Studio Code - Insiders.app",
        "Cursor.app",
        "Zed.app",
        "Sublime Text.app",
        "IntelliJ IDEA.app",
        "IntelliJ IDEA CE.app",
        "Xcode.app",
    ])
    // Anything installed somewhere unusual — Setapp, a nix profile, a CLI-only editor —
    // still announces itself on PATH.
    .or_else(|| {
        ["code", "code-insiders", "cursor", "zed", "subl", "idea"]
            .iter()
            .find_map(|n| which(n))
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn find_editor() -> Option<PathBuf> {
    which("code").or_else(|| which("code-insiders"))
}

/// Terminals: third-party first, falling back to the one that ships with the system
#[cfg(windows)]
fn find_terminal() -> Option<PathBuf> {
    // wt.exe is exposed through a WindowsApps execution alias, so which finds it
    which("wt.exe")
        .or_else(|| env_path("ProgramFiles", r"PowerShell\7\pwsh.exe").filter(|p| p.is_file()))
        .or_else(|| which("pwsh.exe"))
        .or_else(|| which("powershell.exe"))
}

#[cfg(target_os = "macos")]
fn find_terminal() -> Option<PathBuf> {
    // Terminal.app is last on purpose: it is always present, so anything before it is a
    // deliberate choice by the user and should win.
    find_bundle(&[
        "iTerm.app",
        "Ghostty.app",
        "WezTerm.app",
        "kitty.app",
        "Alacritty.app",
        "Warp.app",
        "Hyper.app",
        "Utilities/Terminal.app",
        "Terminal.app",
    ])
    .or_else(|| {
        ["wezterm", "kitty", "alacritty"]
            .iter()
            .find_map(|n| which(n))
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn find_terminal() -> Option<PathBuf> {
    which("wezterm")
        .or_else(|| which("alacritty"))
        .or_else(|| which("x-terminal-emulator"))
}

fn detach(mut cmd: Command) -> Result<(), String> {
    no_window(&mut cmd);
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start it: {e}"))?;

    // Reaped on a thread of its own rather than dropped. Dropping a Child does not wait, so
    // on unix every "open in editor" and "open in terminal" left a zombie behind for as long
    // as GitDash ran — invisible, but it is one process table entry per click, and `open -a`
    // exits immediately so the wait costs nothing.
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

pub struct SystemExternalOpen;

impl ExternalOpenPort for SystemExternalOpen {
    fn has_editor(&self) -> bool {
        find_editor().is_some()
    }

    fn has_terminal(&self) -> bool {
        find_terminal().is_some()
    }

    fn open_in_editor(&self, path: String) -> Result<(), String> {
        let exe = find_editor().ok_or("Couldn't find an editor")?;

        #[cfg(target_os = "macos")]
        {
            // The lookup can return either an application bundle or a plain executable found
            // on PATH, and the two launch in completely different ways: `open -a` insists on a
            // bundle, and a bundle is a directory that cannot be exec'd at all.
            if exe.extension().is_some_and(|e| e == "app") {
                let mut c = Command::new("/usr/bin/open");
                c.arg("-a").arg(&exe).arg(native(&path));
                return detach(c);
            }
            let mut c = Command::new(&exe);
            c.arg(native(&path));
            detach(c)
        }

        #[cfg(windows)]
        {
            detach(editor_command(&exe, &native(&path)))
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut c = Command::new(&exe);
            c.arg(native(&path));
            detach(c)
        }
    }

    fn open_in_terminal(&self, path: String) -> Result<(), String> {
        let exe = find_terminal().ok_or("Couldn't find a terminal")?;
        let dir = native(&path);

        #[cfg(target_os = "macos")]
        {
            if exe.extension().is_some_and(|e| e == "app") {
                let mut c = Command::new("/usr/bin/open");
                c.arg("-a").arg(&exe).arg(&dir);
                return detach(c);
            }
            // kitty / wezterm / alacritty off PATH: none of them share a spelling for "open
            // here", but all of them inherit the working directory they were started in.
            let mut c = Command::new(&exe);
            c.current_dir(&dir);
            detach(c)
        }

        #[cfg(windows)]
        {
            // A terminal exists to be seen, so CREATE_NO_WINDOW must never be added here
            return terminal_command(&exe, &dir)
                .stdin(Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Couldn't start the terminal: {e}"));
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut c = Command::new(&exe);
            c.current_dir(&dir);
            detach(c)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn args(command: &Command) -> Vec<&OsStr> {
        command.get_args().collect()
    }

    const HOSTILE: &str = "repo/x&calc,%PATH%;y|z.txt";

    #[test]
    fn the_vs_code_shim_resolves_to_the_executable_beside_its_bin_folder() {
        let install = PathBuf::from("Microsoft VS Code");
        assert_eq!(
            shim_target(&install.join("bin").join("code.cmd")),
            Some(install.join("Code.exe"))
        );
        assert_eq!(
            shim_target(&install.join("BIN").join("CODE.CMD")),
            Some(install.join("Code.exe"))
        );
        assert_eq!(shim_target(&install.join("code.cmd")), None);
        assert_eq!(shim_target(&install.join("bin").join("cursor.cmd")), None);
    }

    #[test]
    fn an_editor_shim_is_the_program_itself_and_the_path_one_argument() {
        let shim = PathBuf::from("bin").join("code.cmd");
        let command = editor_command(&shim, HOSTILE);
        assert_eq!(command.get_program(), shim.as_os_str());
        assert_eq!(args(&command), [OsStr::new(HOSTILE)]);
    }

    #[test]
    fn windows_terminal_gets_the_directory_with_its_command_separator_escaped() {
        let command = terminal_command(Path::new("wt.exe"), r"C:\a;new-tab;b");
        assert_eq!(
            args(&command),
            [OsStr::new("-d"), OsStr::new(r"C:\a\;new-tab\;b")]
        );
    }

    #[test]
    fn powershell_starts_in_the_directory_without_parsing_its_name() {
        let dir = "C:/a'; calc; '$(calc)";
        let command = terminal_command(Path::new("pwsh.exe"), dir);
        assert_eq!(args(&command), [OsStr::new("-NoExit")]);
        assert_eq!(command.get_current_dir(), Some(Path::new(dir)));
    }
}
