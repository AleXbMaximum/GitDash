//! What a repository is called and who it belongs to.

use gitdash_core::Repo;

/// The folder group of a repository directly under a scan folder. It is a label, not a path.
pub const ROOT_FOLDER: &str = "(root)";

fn parts(path: &str) -> impl DoubleEndedIterator<Item = &str> + Clone {
    path.split('/').filter(|part| !part.is_empty())
}

pub fn remote_host(repo: &Repo) -> &str {
    parts(&repo.remote).next().unwrap_or_default()
}

/// Everything between the host and the name, because GitLab groups can nest.
pub fn remote_account(repo: &Repo) -> String {
    let parts: Vec<&str> = parts(&repo.remote).collect();
    match parts.as_slice() {
        [_, account @ .., _] if !account.is_empty() => account.join("/"),
        _ => String::new(),
    }
}

pub fn remote_name(repo: &Repo) -> &str {
    let mut parts = parts(&repo.remote);
    let last = parts.next_back();
    last.filter(|_| parts.next().is_some()).unwrap_or_default()
}

/// The account a row shows. The host is left out when it is the ordinary one.
pub fn owner_label(repo: &Repo) -> String {
    let account = remote_account(repo);
    match remote_host(repo) {
        _ if account.is_empty() => repo.remote.clone(),
        "github.com" => account,
        host => format!("{host}/{account}"),
    }
}

/// `host/account`, by which repositories are grouped and workspace rules choose them.
pub fn owner(repo: &Repo) -> String {
    let account = remote_account(repo);
    if !account.is_empty() {
        return format!("{}/{account}", remote_host(repo));
    }
    match repo.remote.as_str() {
        "" => "(no remote)".to_string(),
        remote => remote.to_string(),
    }
}

/// How many owner colours an interface keeps.
pub const PALETTE_SIZE: u32 = 8;

/// Which of an interface's owner colours stands for `key`: always the same one for the same
/// name, so an account keeps its colour from one launch, and one app, to the next.
pub fn palette(key: &str) -> u32 {
    let hash = key.encode_utf16().fold(5381u32, |hash, unit| {
        hash.wrapping_mul(33).wrapping_add(u32::from(unit))
    });
    hash % PALETTE_SIZE
}

/// The account GitDash would look up a saved sign-in for. SSH uses keys instead.
pub fn credential_account(repo: &Repo) -> Option<String> {
    let url = repo.remote_url.to_lowercase();
    let over_http = url.starts_with("https://") || url.starts_with("http://");
    (over_http && !remote_account(repo).is_empty()).then(|| owner(repo))
}

/// Whether the branch tracks something other than `origin/<its own name>`.
///
/// `upstream` is for reading only: remote and branch names may both contain `/`, so it cannot be
/// taken apart again.
pub fn has_unusual_upstream(repo: &Repo) -> bool {
    let tracked = &repo.upstream_remote_ref;
    // Git accepts `branch.main.merge = main`, without the prefix.
    let tracked = tracked.strip_prefix("refs/heads/").unwrap_or(tracked);
    !repo.upstream.is_empty() && (repo.upstream_remote != "origin" || tracked != repo.branch)
}

/// The first folder below the scan folder, by which the folder view groups.
pub fn top_folder(repo: &Repo) -> &str {
    let mut parts = parts(&repo.rel);
    let first = parts.next();
    first
        .filter(|_| parts.next().is_some())
        .unwrap_or(ROOT_FOLDER)
}

pub fn folder_name(repo: &Repo) -> &str {
    parts(&repo.rel).next_back().unwrap_or(&repo.rel)
}

/// What a row is titled, which is never empty.
pub fn title(repo: &Repo) -> &str {
    match remote_name(repo) {
        "" => folder_name(repo),
        name => name,
    }
}

/// The web page of a remote, when its host is certain.
pub fn web_address(remote: &str) -> Option<String> {
    let (host, path) = remote.split_once('/')?;
    if path.is_empty() {
        return None;
    }
    // Without a dot it is an alias from the user's SSH configuration.
    let host = match host.to_lowercase() {
        _ if host.contains('.') => host,
        alias if alias.contains("github") => "github.com",
        alias if alias.contains("gitlab") => "gitlab.com",
        _ => return None,
    };
    Some(format!("https://{host}/{path}"))
}

#[cfg(test)]
mod tests {
    /// The colours TypeScript's `ownerColor` gave these names, so no account changes colour.
    #[test]
    fn an_owner_keeps_the_colour_it_had() {
        let cases = [
            ("github.com/ada", 2),
            ("github.com/bob", 7),
            ("(no remote)", 7),
            ("gitlab.com/Zoë", 0),
        ];
        for (key, index) in cases {
            assert_eq!(super::palette(key), index, "{key}");
        }
    }
}
