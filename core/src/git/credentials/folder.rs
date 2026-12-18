//! The folder every GitDash program shares, whatever its own identifier: the engine keeps its
//! credential store here, and the desktop apps keep what they must see of each other.

use std::path::PathBuf;

pub fn shared_folder() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(home)
            .join("GitDash")
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support/GitDash")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"))
            .join("gitdash")
    }
}

fn home() -> PathBuf {
    #[cfg(windows)]
    let key = "USERPROFILE";
    #[cfg(not(windows))]
    let key = "HOME";
    std::env::var_os(key).map(PathBuf::from).unwrap_or_default()
}
