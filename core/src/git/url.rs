//! Remote-address display normalization.

/// Normalize common Git URLs to `host/owner/repository` for display and grouping.
pub fn normalize_remote(url: &str) -> String {
    let mut s = url.trim();
    let mut had_scheme = false;

    if let Some(stripped) = s.strip_suffix(".git") {
        s = stripped;
    }
    if let Some(pos) = s.find("://") {
        if s[..pos].chars().all(|c| c.is_ascii_lowercase()) {
            s = &s[pos + 3..];
            had_scheme = true;
        }
    }
    let host_end = s.find('/').unwrap_or(s.len());
    if let Some(at) = s[..host_end].find('@') {
        s = &s[at + 1..];
    }

    // A Windows drive colon is not the separator in an scp-style remote.
    let is_drive = s.len() >= 3
        && s.as_bytes()[1] == b':'
        && s.as_bytes()[0].is_ascii_alphabetic()
        && (s.as_bytes()[2] == b'/' || s.as_bytes()[2] == b'\\');
    if !is_drive {
        let seg_end = s.find('/').unwrap_or(s.len());
        if let Some(colon) = s[..seg_end].find(':') {
            let between = &s[colon + 1..seg_end];
            // Only a URL with a scheme can distinguish a numeric port from a numeric owner.
            if had_scheme && !between.is_empty() && between.bytes().all(|b| b.is_ascii_digit()) {
                return format!("{}{}", &s[..colon], &s[seg_end..]);
            }
            return format!("{}/{}", &s[..colon], &s[colon + 1..]);
        }
    }
    s.to_string()
}

/// Rewrite an ssh-shaped remote's host through a resolver before display normalisation,
/// returning the rewritten address and the alias that was resolved — empty when nothing
/// was.
///
/// Only ssh ever consults the client configuration, so only ssh-shaped addresses are
/// eligible: the scp-like `[user@]host:path` form and explicit `ssh://` URLs. Every
/// other spelling — https, git://, file://, bare and Windows-drive paths — comes back
/// untouched, because rewriting a host ssh would never be asked about invents an alias
/// that does not exist.
///
/// The rewrite feeds `normalize_remote` for grouping and labels only. It must never
/// feed a clone or a fetch: the alias is what makes ssh pick this repository's key, so
/// `remote_url` keeps it.
pub fn resolve_ssh_host(url: &str, resolve: impl Fn(&str) -> Option<String>) -> (String, String) {
    let s = url.trim();
    let Some((start, end)) = ssh_host_range(s) else {
        return (url.to_string(), String::new());
    };
    let host = &s[start..end];
    let resolved = match resolve(host) {
        // Mapping an alias onto itself is a configured no-op, not an alias worth naming.
        Some(name) if !name.is_empty() && name != host => name,
        _ => return (url.to_string(), String::new()),
    };
    let mut out = String::with_capacity(s.len() + resolved.len());
    out.push_str(&s[..start]);
    out.push_str(&resolved);
    out.push_str(&s[end..]);
    (out, host.to_string())
}

/// Byte range of the host token ssh would be asked to reach, or `None` when the address
/// does not travel over ssh. An IPv6 literal in brackets is left alone: it is already a
/// concrete address, and the bracket syntax is not worth reassembling.
fn ssh_host_range(s: &str) -> Option<(usize, usize)> {
    if let Some(rest) = s.strip_prefix("ssh://") {
        let base = "ssh://".len();
        let authority = &rest[..rest.find('/').unwrap_or(rest.len())];
        let host_off = authority.find('@').map_or(0, |at| at + 1);
        let host = &authority[host_off..];
        let start = base + host_off;
        let end = start + host.find(':').unwrap_or(host.len());
        if start == end || s[start..].starts_with('[') {
            return None;
        }
        return Some((start, end));
    }
    // Any other scheme is not ssh — the same sniff normalize_remote applies.
    if let Some(pos) = s.find("://") {
        if s[..pos].chars().all(|c| c.is_ascii_lowercase()) {
            return None;
        }
    }
    // scp-like: a colon before the first slash separates host from path — unless it is
    // a Windows drive, which is a local path.
    let is_drive = s.len() >= 3
        && s.as_bytes()[1] == b':'
        && s.as_bytes()[0].is_ascii_alphabetic()
        && (s.as_bytes()[2] == b'/' || s.as_bytes()[2] == b'\\');
    if is_drive {
        return None;
    }
    let seg_end = s.find('/').unwrap_or(s.len());
    let colon = s[..seg_end].find(':')?;
    let start = s[..colon].find('@').map_or(0, |at| at + 1);
    if start == colon || s[start..].starts_with('[') {
        return None;
    }
    Some((start, colon))
}

/// Split the conventional display form; command paths carry exact remote/ref fields instead.
pub fn split_upstream(upstream: &str) -> (String, String) {
    match upstream.find('/') {
        Some(i) => (upstream[..i].to_string(), upstream[i + 1..].to_string()),
        None => (upstream.to_string(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_supported_remote_spellings() {
        let cases = [
            ("git@github.com:owner/repo.git", "github.com/owner/repo"),
            ("https://github.com/owner/repo.git", "github.com/owner/repo"),
            ("https://github.com/owner/repo", "github.com/owner/repo"),
            (
                "ssh://git@github.com:2222/owner/repo.git",
                "github.com/owner/repo",
            ),
            ("git@github.com:12345/repo.git", "github.com/12345/repo"),
            ("https://h/o/r.git.git", "h/o/r.git"),
            (r"C:\repos\r", r"C:\repos\r"),
            ("D:/repos/r", "D:/repos/r"),
            ("file:///srv/git/r.git", "/srv/git/r"),
            ("/srv/git/r", "/srv/git/r"),
            ("https://h/o/r@v2", "h/o/r@v2"),
            ("  git@github.com:o/r.git\n", "github.com/o/r"),
            ("", ""),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_remote(input), expected, "{input:?}");
        }
    }

    #[test]
    fn resolves_only_hosts_that_ssh_would_be_asked_about() {
        let table = |host: &str| match host {
            "gh2" => Some("github.com".to_string()),
            "same" => Some("same".to_string()),
            _ => None,
        };
        let cases = [
            // The two ssh shapes are rewritten and name their alias.
            ("git@gh2:o/r.git", "git@github.com:o/r.git", "gh2"),
            ("gh2:o/r.git", "github.com:o/r.git", "gh2"),
            (
                "ssh://git@gh2/o/r.git",
                "ssh://git@github.com/o/r.git",
                "gh2",
            ),
            (
                "ssh://git@gh2:2222/o/r.git",
                "ssh://git@github.com:2222/o/r.git",
                "gh2",
            ),
            ("  git@gh2:o/r.git\n", "git@github.com:o/r.git", "gh2"),
            // Everything else is left exactly as spelled.
            ("https://gh2/o/r.git", "https://gh2/o/r.git", ""),
            ("file:///srv/gh2", "file:///srv/gh2", ""),
            ("git@unknown:o/r.git", "git@unknown:o/r.git", ""),
            ("git@same:o/r.git", "git@same:o/r.git", ""),
            (r"C:\repos\gh2", r"C:\repos\gh2", ""),
            ("D:/repos/gh2", "D:/repos/gh2", ""),
            ("/srv/git/r", "/srv/git/r", ""),
            ("ssh://[::1]/o/r", "ssh://[::1]/o/r", ""),
            ("", "", ""),
        ];
        for (input, url, alias) in cases {
            let (got_url, got_alias) = resolve_ssh_host(input, table);
            assert_eq!(
                (got_url.as_str(), got_alias.as_str()),
                (url, alias),
                "{input:?}"
            );
        }

        // The composition the probe performs: resolve for display, then normalize.
        let (display, alias) = resolve_ssh_host("git@gh2:AleXbMaximum/AMaxOffer.git", table);
        assert_eq!(
            normalize_remote(&display),
            "github.com/AleXbMaximum/AMaxOffer"
        );
        assert_eq!(alias, "gh2");
    }

    #[test]
    fn splits_only_the_first_upstream_separator() {
        let cases = [
            ("origin/feature/x", ("origin", "feature/x")),
            ("origin", ("origin", "")),
            ("", ("", "")),
        ];
        for (input, (remote, branch)) in cases {
            assert_eq!(
                split_upstream(input),
                (remote.to_string(), branch.to_string()),
                "{input:?}"
            );
        }
    }
}
