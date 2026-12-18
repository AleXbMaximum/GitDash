//! System notifications. Only macOS is implemented for now; every other platform is a
//! no-op — `--notify` neither errors nor does anything there, so scripts can pass the
//! flag unconditionally.

#[cfg(target_os = "macos")]
pub fn post(msg: &str) {
    // Go through osascript rather than UNUserNotificationCenter: that one requires the
    // caller to have a bundle id, which a bare command-line binary does not have
    let script = format!(
        "display notification \"{}\" with title \"GitDash\"",
        msg.replace('\\', "").replace('"', "'")
    );
    let _ = std::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .status();
}

#[cfg(not(target_os = "macos"))]
pub fn post(_msg: &str) {}
