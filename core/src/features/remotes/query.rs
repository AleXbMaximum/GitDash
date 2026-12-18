//! Ask the remotes what they hold, without fetching any of it (--remote-check).
//!
//! Why this sits beside `--fetch-only`, which answers a similar-sounding question: a fetch
//! downloads objects and rewrites the remote-tracking refs inside `.git`. That costs a real
//! transfer, and it moves files the local watcher is watching, so a fetch on a schedule also
//! generates work for the watcher on every round. All of that is worth paying once somebody
//! is about to act on the answer. None of it is worth paying to learn whether there is
//! anything worth opening the window for.
//!
//! `git ls-remote` is one round trip that downloads nothing and writes nothing: it returns
//! the remote's refs with their shas. Whether this clone already holds that sha is then a
//! purely local question, and `git cat-file -e` answers it without a network at all.
//! Together they settle "is there anything new" while leaving the repository untouched,
//! which is the entire question a background check has.
//!
//! What it gives up is the number. `behind` is "how many commits", and only a fetch can
//! know that; this says yes or no. For a background check that is the right trade, because
//! its only decision is whether to interrupt you — and the moment you look, a real fetch
//! runs and produces the count.
//!
//! Read-only, which is why it belongs on the query side rather than the command side: nothing
//! it runs can change what `git status` says.

use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::Obj;
use crate::support::pool;
use std::collections::HashMap;
use std::path::Path;

/// Configured remote names in Git's own spelling.
///
/// Name discovery is read-only remote state, shared by explicit remote commands rather than
/// owned by any one mutation.
pub fn names(dir: &Path) -> Vec<String> {
    git::command::run(dir, &["remote"])
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Resolve the one effective push endpoint an identity-bound operation may contact.
///
/// Git intentionally supports several `pushurl` values, but one confirmation cannot describe
/// a partially successful write to several servers. Explicit branch publication and deletion
/// therefore refuse that configuration instead of silently widening their destination set.
pub fn single_push_endpoint(dir: &Path, remote: &str) -> Result<String, String> {
    let endpoints = push_endpoints(dir, remote)?;
    match endpoints.as_slice() {
        [endpoint] => Ok(endpoint.clone()),
        [] => Err(format!("remote {remote} has no push destination")),
        _ => Err(format!(
            "remote {remote} has several push destinations; choose a single push URL before this operation"
        )),
    }
}

pub fn fetch_endpoints(dir: &Path, remote: &str) -> Result<Vec<String>, String> {
    configured_endpoints(dir, remote, false)
}

pub fn push_endpoints(dir: &Path, remote: &str) -> Result<Vec<String>, String> {
    configured_endpoints(dir, remote, true)
}

fn configured_endpoints(dir: &Path, remote: &str, push: bool) -> Result<Vec<String>, String> {
    let mut args = vec!["remote", "get-url"];
    if push {
        args.push("--push");
    }
    args.extend(["--all", "--", remote]);
    let out = git::command::run(dir, &args);
    if !out.ok() {
        return Err(format!(
            "could not resolve remote {remote}'s {} destinations",
            if push { "push" } else { "fetch" }
        ));
    }
    out.lines()
        .filter(|endpoint| !endpoint.is_empty())
        .map(|endpoint| concrete_remote_endpoint(dir, endpoint))
        .collect()
}

/// Convert a configured local-path destination into an absolute operand that cannot be
/// reinterpreted as another configured remote name. Network URL and scp spellings already
/// have syntax remote names cannot use and remain byte-for-byte unchanged.
pub fn concrete_remote_endpoint(dir: &Path, endpoint: &str) -> Result<String, String> {
    if endpoint.is_empty() || endpoint.trim() != endpoint || endpoint.chars().any(char::is_control)
    {
        return Err("the push destination is not a non-empty single-line endpoint".to_string());
    }
    let bytes = endpoint.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    let first_slash = endpoint.find(['/', '\\']).unwrap_or(endpoint.len());
    let network_spelling = endpoint.contains("://")
        || endpoint.contains("::")
        || (!windows_drive && endpoint[..first_slash].contains(':'));
    if network_spelling {
        return Ok(endpoint.to_string());
    }
    let path = Path::new(endpoint);
    let anchored = if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    };
    anchored
        .canonicalize()
        .map(crate::support::path::simplify)
        .map(|path| path.display().to_string())
        .map_err(|_| "could not resolve the configured filesystem push destination".to_string())
}

/// Read one branch from the exact endpoint a subsequent push will use.
pub fn branch_oid_at_push_endpoint(
    dir: &Path,
    endpoint: &str,
    branch: &str,
    timeout: u64,
) -> Result<Option<String>, String> {
    let destination_ref = format!("refs/heads/{branch}");
    let out = git::command::run_timeout(
        dir,
        &[
            "ls-remote",
            "--heads",
            "--",
            endpoint,
            destination_ref.as_str(),
        ],
        timeout,
    );
    if !out.ok() {
        let reason = format!(
            "could not inspect remote branch {destination_ref}: {}",
            super::privacy::failure_reason_within(&out, endpoint, timeout)
        );
        return Err(reason);
    }
    let rows: Vec<&str> = out.lines().filter(|line| !line.trim().is_empty()).collect();
    match rows.as_slice() {
        [] => Ok(None),
        [row] => {
            let mut fields = row.split_whitespace();
            let oid = fields.next().unwrap_or_default();
            let name = fields.next().unwrap_or_default();
            if !valid_oid(oid) || name != destination_ref || fields.next().is_some() {
                return Err(format!(
                    "remote returned a malformed answer for {destination_ref}"
                ));
            }
            Ok(Some(oid.to_string()))
        }
        _ => Err(format!(
            "remote returned several answers for exact branch {destination_ref}"
        )),
    }
}

fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// One remote's answer.
///
/// Also the wire shape: the JSON is written from these fields and ts-rs exports
/// `app/src/client/generated/engine/RemoteCheck.ts` from the same declaration.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct RemoteCheck {
    pub path: String,
    pub rel: String,
    /// The remote holds at least one commit this clone does not
    pub behind: bool,
    /// Why there is no answer, empty when `behind` means what it says.
    ///
    /// A clone with no upstream and a remote that could not be reached both come back with
    /// `behind: false`, and neither of them is the same thing as being up to date. Whoever
    /// reads this has to tell the three apart, so the reason is carried rather than folded
    /// into the boolean.
    pub message: String,
}

impl RemoteCheck {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .b("behind", self.behind)
            .s("message", &self.message)
            .done()
    }
}

/// Ask all of these remotes. `jobs` is the network concurrency, not the core count — the
/// limit here is how many connections one host will welcome.
///
/// The unit of parallel work is a **family group** rather than a repository: every work
/// tree of one repository asking one remote shares a single `ls-remote` carrying all their
/// refspecs. The trees are necessarily on different branches (git refuses to check one out
/// twice), so their questions differ — but the *connection* is what a round trip costs, and
/// one connection answers any number of refspecs. Ordinary repositories form groups of one
/// and behave exactly as they always have.
pub fn check(repos: &[Repo], jobs: usize, timeout: u64) -> Vec<RemoteCheck> {
    let groups = family_groups(repos);
    let answered = pool::map(&groups, jobs, |g| check_family(g, timeout));

    // Scatter back into the callers' order — the groups reshuffled it, and `--repo a --repo
    // b` answering as b, a would read as the wrong repository's news.
    let mut slots: Vec<Option<RemoteCheck>> = repos.iter().map(|_| None).collect();
    for group in answered {
        for (at, check) in group {
            slots[at] = Some(check);
        }
    }
    debug_assert!(
        slots.iter().all(Option::is_some),
        "every repo gets exactly one answer"
    );
    slots.into_iter().flatten().collect()
}

/// Check targets, one group per network conversation — the same key transfer scheduling fetches
/// by: `Repo::family_root` plus the remote's exact configured name, with anything lacking
/// that identity standing alone (its answer is a message, not a round trip).
fn family_groups(repos: &[Repo]) -> Vec<Vec<(usize, &Repo)>> {
    let mut groups: Vec<Vec<(usize, &Repo)>> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();

    for (i, r) in repos.iter().enumerate() {
        if r.upstream_remote.is_empty() || r.upstream_remote_ref.is_empty() {
            groups.push(vec![(i, r)]);
        } else {
            let key = (r.family_root().to_string(), r.upstream_remote.clone());
            match index.get(&key) {
                Some(&at) => groups[at].push((i, r)),
                None => {
                    index.insert(key, groups.len());
                    groups.push(vec![(i, r)]);
                }
            }
        }
    }
    groups
}

/// One group's answers: at most one round trip, then a purely local question per member.
fn check_family(members: &[(usize, &Repo)], timeout: u64) -> Vec<(usize, RemoteCheck)> {
    let blank = |repo: &Repo| RemoteCheck {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
        ..Default::default()
    };

    let mut out = Vec::new();
    let mut asking: Vec<(usize, &Repo, String, String)> = Vec::new();
    for (i, repo) in members {
        if !repo.upstream_remote.is_empty() && !repo.upstream_remote_ref.is_empty() {
            asking.push((
                *i,
                repo,
                repo.upstream_remote.clone(),
                repo.upstream_remote_ref.clone(),
            ));
        } else {
            let mut c = blank(repo);
            c.message = if repo.upstream.is_empty() {
                "No upstream branch, so there is nothing to compare against".to_string()
            } else {
                format!(
                    "Cannot read the configured remote target for '{}'",
                    repo.upstream
                )
            };
            out.push((*i, c));
        }
    }
    let Some((_, first, remote, _)) = asking.first() else {
        return out;
    };

    // One connection, every member's question. Which member's directory it runs in is
    // immaterial: the remote's address comes from the config the whole family shares.
    let mut args = vec!["ls-remote".to_string(), "--".to_string(), remote.clone()];
    args.extend(
        asking
            .iter()
            .map(|(_, _, _, remote_ref)| remote_ref.clone()),
    );
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let ls = git::command::run_timeout(Path::new(&first.path), &argv, timeout);
    if !ls.ok() {
        let why = ls.err_reason_within(timeout);
        for (i, repo, remote, _) in &asking {
            let mut c = blank(repo);
            c.message = format!("Couldn't reach {remote}: {why}");
            out.push((*i, c));
        }
        return out;
    }

    // `<sha>\t<refname>` per line, one per ref that exists. Keyed by refname because the
    // answers come back in the remote's order, not the asking order.
    let found: HashMap<&str, &str> = ls
        .stdout
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?, it.next()?)).map(|(sha, name)| (name, sha))
        })
        .collect();

    for (i, repo, remote, remote_ref) in &asking {
        let mut c = blank(repo);
        let label = remote_ref.strip_prefix("refs/heads/").unwrap_or(remote_ref);
        match found.get(remote_ref.as_str()) {
            // No line back means the ref is gone from the remote. That is emphatically not
            // "up to date" — the branch this clone follows has been deleted or renamed — so
            // it is reported rather than passed off as nothing to do.
            None => c.message = format!("{label} is no longer on {remote}"),
            // Holding the object already is the whole test. `^{commit}` makes it fail on a
            // sha that is present but is not a commit, rather than quietly counting as up
            // to date. Asked in the member's own directory, though any of them would do —
            // the object store is as shared as the config.
            Some(sha) => {
                c.behind = !git::command::run(
                    Path::new(&repo.path),
                    &["cat-file", "-e", &format!("{sha}^{{commit}}")],
                )
                .ok();
            }
        }
        out.push((*i, c));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn repo(path: &str, main_path: &str, upstream: &str) -> Repo {
        let (remote, branch) = upstream.split_once('/').unwrap_or(("", ""));
        repo_exact(
            path,
            main_path,
            upstream,
            remote,
            if branch.is_empty() {
                String::new()
            } else {
                format!("refs/heads/{branch}")
            },
        )
    }

    fn repo_exact(
        path: &str,
        main_path: &str,
        upstream: &str,
        remote: &str,
        remote_ref: String,
    ) -> Repo {
        Repo {
            path: path.to_string(),
            rel: path.trim_start_matches('/').to_string(),
            main_path: main_path.to_string(),
            upstream: upstream.to_string(),
            upstream_remote: remote.to_string(),
            upstream_remote_ref: remote_ref,
            ..Repo::default()
        }
    }

    #[test]
    fn a_family_on_one_remote_shares_one_conversation_and_strangers_do_not() {
        let repos = vec![
            repo("/c/main", "", "origin/main"),
            repo("/c/wt", "/c/main", "origin/side"),
            repo("/c/other", "", "origin/main"),
            repo("/c/bare", "", ""),
        ];
        let groups = family_groups(&repos);
        let shape: Vec<Vec<usize>> = groups
            .iter()
            .map(|g| g.iter().map(|(i, _)| *i).collect())
            .collect();
        assert_eq!(
            shape,
            vec![vec![0, 1], vec![2], vec![3]],
            "the two trees of /c/main ask origin together; /c/other is on a remote *called* \
             the same but is a different repository, and no upstream at all is answered \
             locally, alone"
        );
    }

    #[test]
    fn a_slash_remote_and_its_prefix_are_not_grouped_by_the_same_display_string() {
        let repos = vec![
            repo_exact(
                "/c/main",
                "",
                "team/origin/main",
                "team/origin",
                "refs/heads/main".to_string(),
            ),
            repo_exact(
                "/c/wt",
                "/c/main",
                "team/origin/main",
                "team",
                "refs/heads/origin/main".to_string(),
            ),
        ];
        let shape: Vec<Vec<usize>> = family_groups(&repos)
            .iter()
            .map(|group| group.iter().map(|(index, _)| *index).collect())
            .collect();
        assert_eq!(shape, vec![vec![0], vec![1]]);
    }

    /// The one path through `check` that needs no network: repositories whose answer is a
    /// message. What it pins is the scatter — grouping reshuffles the work, and the answers
    /// have to come back in the callers' order all the same.
    #[test]
    fn answers_come_back_in_the_order_the_repositories_were_given() {
        let repos = vec![
            repo("/c/b", "", ""),
            repo("/c/a", "", ""),
            repo("/c/c", "", ""),
        ];
        let out = check(&repos, 2, 5);
        let paths: Vec<&str> = out.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(
            paths,
            vec!["/c/b", "/c/a", "/c/c"],
            "the GUI and --json consumers pair answers to rows by position as well as by \
             path; a reshuffled array reads as the wrong repository's news"
        );
        assert!(out.iter().all(|c| c.message.contains("No upstream branch")));
    }

    #[test]
    fn an_option_shaped_remote_name_is_an_ls_remote_operand() {
        let root = std::env::temp_dir().join(format!(
            "gitdash-remote-check-option-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let up = root.join("up");
        let down = root.join("down");
        std::fs::create_dir_all(&up).unwrap();

        let sh = |dir: &Path, args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .output()
                .unwrap_or_else(|error| panic!("could not run git {args:?}: {error}"));
            assert!(
                out.status.success(),
                "fixture git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };

        sh(&up, &["init", "-q", "-b", "main"]);
        sh(&up, &["config", "user.email", "t@example.com"]);
        sh(&up, &["config", "user.name", "t"]);
        std::fs::write(up.join("seed.txt"), "seed\n").unwrap();
        sh(&up, &["add", "--", "seed.txt"]);
        sh(&up, &["commit", "-qm", "seed"]);
        sh(&root, &["clone", "-q", &up.display().to_string(), "down"]);
        sh(&down, &["remote", "rename", "--", "origin", "--all"]);

        let repo = repo_exact(
            &down.display().to_string(),
            "",
            "--all/main",
            "--all",
            "refs/heads/main".to_string(),
        );
        let answers = check(&[repo], 1, 5);

        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].message, "");
        assert!(!answers[0].behind);
        let _ = std::fs::remove_dir_all(&root);
    }
}
