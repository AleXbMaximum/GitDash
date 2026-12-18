//! Compare-and-stop maintenance of local remote-tracking refs after URL-pinned pushes.

use crate::git;
use std::path::Path;

pub fn record(
    dir: &Path,
    remote: &str,
    branch: &str,
    expected_oid: &str,
) -> Result<String, String> {
    let tracking_ref = format!("refs/remotes/{remote}/{branch}");
    let observed = git::command::run(dir, &["rev-parse", "--verify", "-q", tracking_ref.as_str()]);
    let expected_old = match observed.code {
        0 if valid_oid(observed.text()) => observed.text().to_ascii_lowercase(),
        1 => "0".repeat(expected_oid.len()),
        _ => {
            return Err(format!(
                "could not inspect local tracking ref {tracking_ref}: {}",
                observed.err_reason()
            ))
        }
    };
    if expected_old == expected_oid {
        return Ok(tracking_ref);
    }
    let updated = git::command::run(
        dir,
        &[
            "update-ref",
            tracking_ref.as_str(),
            expected_oid,
            expected_old.as_str(),
        ],
    );
    if !updated.ok() {
        return Err(format!(
            "local tracking ref {tracking_ref} changed before it could record the verified remote commit"
        ));
    }
    let verified = git::command::run(dir, &["rev-parse", "--verify", "-q", tracking_ref.as_str()]);
    if !verified.ok() || verified.text() != expected_oid {
        return Err(format!(
            "local tracking ref {tracking_ref} did not retain the verified remote commit"
        ));
    }
    Ok(tracking_ref)
}

fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
}
