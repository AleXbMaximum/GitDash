//! What every child process this app starts needs: finding an executable, giving it an
//! environment it can work in, terminating it coherently, and not flashing a console window
//! at the user.
//!
//! The engine, launchers, terminal, and agents reach this boundary for the answers they
//! share. They are not interchangeable details: the PATH block below is the difference
//! between a GUI build finding git and not finding it, the directory order inside it is
//! load-bearing, and graceful termination is what gives a CLI child the chance to clean up
//! its own descendants.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Give the child process no console window. Starting a command-line program from a GUI
/// without this flashes a black box on every call, and one scan makes several.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Apply it. A no-op off Windows, so call sites need no `cfg` of their own.
///
/// Deliberately not applied when the external-open adapter launches a terminal — a terminal
/// exists to be seen.
pub fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    #[cfg(not(windows))]
    let _ = cmd;
}

/// The PATH a shell would have given a child, when the host process needs an override.
///
/// A GUI process on macOS inherits launchd's PATH — /usr/bin:/bin:/usr/sbin:/sbin and
/// nothing else — which holds no Homebrew, MacPorts, Nix or version-manager shim, yet the
/// engine has to be able to find git. On Windows the PATH comes from the registry and is
/// complete, so it needs no attention.
///
/// **Appended, not substituted.** Replacing it outright threw away whatever the process
/// was actually given, so a dev run started from a shell lost the developer's own PATH.
/// Appending also keeps /usr/bin ahead of /opt/homebrew: git/command.rs spells `ssh`
/// unqualified inside GIT_SSH_COMMAND, and Homebrew's OpenSSH carries no Apple UseKeychain
/// patch — it aborts outright on that directive, which is in most people's ~/.ssh/config.
pub fn augmented_path() -> Option<OsString> {
    #[cfg(target_os = "macos")]
    {
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        for extra in [
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/opt/local/bin",
        ] {
            let p = PathBuf::from(extra);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
        std::env::join_paths(&dirs).ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Give a `std::process::Command` the shared child PATH policy.
pub fn augment_path(cmd: &mut Command) {
    if let Some(path) = augmented_path() {
        cmd.env("PATH", path);
    }
}

/// A child started to be read rather than seen: nothing on its stdin, both of its streams
/// captured, and the shared PATH and console-window policy already applied.
///
/// Every caller that wants a program's output rather than a terminal wants exactly this
/// preamble, and each line of it is load-bearing — an inherited stderr writes over the user's
/// own console, and a missing PATH is the difference between a packaged build finding the
/// program and not finding it.
pub fn piped<I, S>(exe: &Path, args: I) -> Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    augment_path(&mut cmd);
    no_window(&mut cmd);
    cmd
}

/// Find an executable on PATH.
///
/// Reads the variable rather than the augmented list above, because this answers "what would
/// the user's shell find", which is the question every "is it installed" check is really
/// asking.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// Convert the path the engine gave (on Windows, the forward-slash spelling `D:/Code/foo`)
/// back into the native spelling. Most Windows programs accept forward slashes, but explorer
/// and cmd do not.
pub fn native(path: &str) -> String {
    #[cfg(windows)]
    {
        path.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        path.to_string()
    }
}

/// Start the child as the leader of a new process group, so `terminate_tree` and `kill_tree`
/// reach every descendant that stays in it rather than the direct child alone. A no-op off
/// Unix, where `taskkill /T` already names the tree.
pub fn own_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Ask a child process to stop together with the process tree it owns.
///
/// Unix has a cooperative signal: SIGTERM gives the direct child a chance to clean up what it
/// started before exiting. A child started through `own_process_group` receives it with its
/// whole group. Windows has no equivalent signal, so `taskkill /T` names the tree explicitly;
/// `/F` is required for a non-interactive GUI caller.
pub fn terminate_tree(pid: u32) -> bool {
    #[cfg(unix)]
    {
        const SIGTERM: i32 = 15;
        signal_tree(pid, SIGTERM)
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/T", "/F", "/PID", &pid.to_string()]);
        no_window(&mut cmd);
        cmd.status().map(|s| s.success()).unwrap_or(false)
    }
}

/// The escalation after `terminate_tree` for a tree that ignored the polite signal. Windows
/// needs none: its `terminate_tree` is already forced.
#[cfg(unix)]
pub fn kill_tree(pid: u32) -> bool {
    const SIGKILL: i32 = 9;
    signal_tree(pid, SIGKILL)
}

/// Signal the group `pid` leads, or the process alone when it leads none.
///
/// A group outlives its leader only while other members remain, and POSIX never reuses a pid
/// that still names a group, so a live child's pid can name no group but its own.
#[cfg(unix)]
fn signal_tree(pid: u32, signal: i32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let pid = pid as i32;
    // SAFETY: POSIX kill accepts any integer pid. This one came from Child::id, and an
    // exited process or a missing group is reported as an ordinary nonzero result.
    (unsafe { kill(-pid, signal) }) == 0 || (unsafe { kill(pid, signal) }) == 0
}
