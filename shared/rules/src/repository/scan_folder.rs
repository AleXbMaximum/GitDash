//! Whether a path is inside a folder GitDash scans.

/// Ignores letter case and the direction of slashes. A folder comes from a picker, which spells
/// Windows paths with backslashes; a repository's path comes from Git, which never does. Where the
/// file system tells case apart this can only say yes too often, and both callers then keep or
/// hide something harmless.
pub fn is_inside(path: &str, folders: &[String]) -> bool {
    let path = with_slash(path);
    folders
        .iter()
        .any(|folder| path.starts_with(&with_slash(folder)))
}

fn with_slash(path: &str) -> String {
    let mut path = path.replace('\\', "/").to_lowercase();
    if !path.ends_with('/') {
        path.push('/');
    }
    path
}

/// Keep drive and filesystem roots intact. A backslash in a Unix name is literal.
pub fn normalized(path: &str) -> String {
    let mut path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    while path.len() > 1 && path.ends_with('/') && !(cfg!(windows) && path.ends_with(":/")) {
        path.pop();
    }
    path
}

pub fn same(left: &str, right: &str) -> bool {
    let (left, right) = (normalized(left), normalized(right));
    if cfg!(windows) {
        left.eq_ignore_ascii_case(&right)
    } else {
        left == right
    }
}

/// Keep a missed discovery visible even when a different root later succeeds.
pub fn scan_notes(notes: &str, failed: &[String]) -> String {
    if failed.is_empty() {
        return notes.to_owned();
    }
    let message = format!(
        "Could not scan {}. Choose Rescan to retry.",
        failed.join(", ")
    );
    if notes.is_empty() {
        message
    } else {
        format!("{message}\n{notes}")
    }
}

pub const INVALID_REPORT: &str = "Incomplete folder scan. Choose Rescan to retry.";
