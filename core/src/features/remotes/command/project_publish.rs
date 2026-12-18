//! Publication of a committed local project to one reviewed empty remote.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::features::remotes::command::tracking_ref;
use crate::features::remotes::{privacy, query};
use crate::git;
use std::path::Path;

/// A fully read-only preflight for publishing a committed repository. `add_remote` records
/// whether the reviewed destination must be configured first; `remote_has_branch`
/// distinguishes a fresh empty remote from the recoverable state where an earlier push
/// reached the exact confirmed commit but did not finish setting the local upstream.
pub struct ProjectPublishPlan {
    pub remote: String,
    pub branch: String,
    pub remote_url: String,
    pub expected_head: String,
    pub add_remote: bool,
    remote_has_branch: bool,
    push_endpoint: String,
}

impl ProjectPublishPlan {
    pub fn preview(&self) -> String {
        let oid = short_oid(&self.expected_head);
        let remote = if self.add_remote {
            format!("add remote {} and", self.remote)
        } else {
            format!("reuse remote {} and", self.remote)
        };
        let state = if self.remote_has_branch {
            "the remote already holds that exact branch commit; the push would recover its local upstream"
        } else {
            "the remote advertises no refs"
        };
        format!(
            "(dry-run) would {remote} publish {} at {oid} with a pinned compare-and-stop push; {state}",
            self.branch
        )
    }
}
/// Read every local and remote identity needed for a first project publication without
/// writing either side. This is deliberately separate from `resolve_publish`: publishing a
/// branch in an established clone may choose among existing remotes, while publishing a new
/// project must prove one exact destination URL is empty (or is the one safe retry state).
pub fn resolve_project_publish(
    repo: &Repo,
    branch: &str,
    remote: &str,
    remote_url: &str,
    expected_head: &str,
    timeout: u64,
) -> Result<ProjectPublishPlan, String> {
    resolve_project_publish_checked(repo, branch, remote, remote_url, expected_head, timeout)
        .map_err(|reason| privacy::scrub_text(&reason, remote_url))
}

fn resolve_project_publish_checked(
    repo: &Repo,
    branch: &str,
    remote: &str,
    remote_url: &str,
    expected_head: &str,
    timeout: u64,
) -> Result<ProjectPublishPlan, String> {
    validate_remote_url(remote_url)?;
    let dir = Path::new(&repo.path);
    verify_unpublished_local(repo, branch, expected_head)?;
    validate_remote_name(dir, remote)?;
    let add_remote = remote_needs_add(dir, remote, remote_url)?;
    let push_endpoint = query::concrete_remote_endpoint(dir, remote_url)?;
    let remote_has_branch =
        inspect_project_remote(dir, &push_endpoint, branch, expected_head, timeout)?;
    Ok(ProjectPublishPlan {
        remote: remote.to_string(),
        branch: branch.to_string(),
        remote_url: remote_url.to_string(),
        expected_head: expected_head.to_string(),
        add_remote,
        remote_has_branch,
        push_endpoint,
    })
}

/// Publish one committed, checked-out branch to a proven-empty remote or the exact supported
/// retry state. The remote is intentionally retained after any later failure: `remote add`
/// may have succeeded before a network refusal, and deleting that useful recovery anchor
/// would hide what happened.
pub fn publish_project(
    repo: &Repo,
    branch: &str,
    remote: &str,
    remote_url: &str,
    expected_head: &str,
    timeout: u64,
) -> OpResult {
    let result = execute_project_publish(repo, branch, remote, remote_url, expected_head, timeout);
    privacy::scrub_result(result, remote_url)
}

fn execute_project_publish(
    repo: &Repo,
    branch: &str,
    remote: &str,
    remote_url: &str,
    expected_head: &str,
    timeout: u64,
) -> OpResult {
    let dir = Path::new(&repo.path);
    let plan =
        match resolve_project_publish(repo, branch, remote, remote_url, expected_head, timeout) {
            Ok(plan) => plan,
            Err(reason) => return res(repo, Status::Failed, reason),
        };

    let mut added_remote = false;
    if plan.add_remote {
        let out = git::command::run(
            dir,
            &[
                "remote",
                "add",
                "--",
                plan.remote.as_str(),
                plan.remote_url.as_str(),
            ],
        );
        if out.ok() {
            added_remote = true;
        } else {
            // Another process may have installed the same reviewed URL after preflight. That
            // state is recoverable; every other add failure remains closed.
            match remote_needs_add(dir, &plan.remote, &plan.remote_url) {
                Ok(false) => {}
                _ => {
                    return res(
                        repo,
                        Status::Failed,
                        format!(
                            "couldn't add remote {}: {}",
                            plan.remote,
                            privacy::failure_reason(&out, &plan.remote_url)
                        ),
                    )
                }
            }
        }
    }

    if let Err(reason) = verify_unpublished_local(repo, &plan.branch, &plan.expected_head) {
        return res(
            repo,
            Status::Failed,
            retain_remote_note(reason, &plan.remote, added_remote),
        );
    }
    match remote_needs_add(dir, &plan.remote, &plan.remote_url) {
        Ok(false) => {}
        Ok(true) => {
            return res(
                repo,
                Status::Failed,
                retain_remote_note(
                    format!("remote {} disappeared before the push", plan.remote),
                    &plan.remote,
                    added_remote,
                ),
            )
        }
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                retain_remote_note(reason, &plan.remote, added_remote),
            )
        }
    }
    let remote_has_branch = match inspect_project_remote(
        dir,
        &plan.push_endpoint,
        &plan.branch,
        &plan.expected_head,
        timeout,
    ) {
        Ok(remote_has_branch) => remote_has_branch,
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                retain_remote_note(reason, &plan.remote, added_remote),
            )
        }
    };
    // The two network reads above can take most of the timeout. Re-read both mutable local
    // inputs immediately before push so a commit, checkout, URL rewrite, or remote edit made
    // while they were in flight cannot silently widen the confirmed operation.
    if let Err(reason) = verify_unpublished_local(repo, &plan.branch, &plan.expected_head) {
        return res(
            repo,
            Status::Failed,
            retain_remote_note(reason, &plan.remote, added_remote),
        );
    }
    if let Err(reason) = remote_needs_add(dir, &plan.remote, &plan.remote_url).and_then(|needed| {
        if needed {
            Err(format!(
                "remote {} disappeared before the push",
                plan.remote
            ))
        } else {
            Ok(())
        }
    }) {
        return res(
            repo,
            Status::Failed,
            retain_remote_note(reason, &plan.remote, added_remote),
        );
    }

    // Pin the source to the reviewed object instead of the movable local branch. The
    // expected-old lease is a compare-and-stop guard, not permission to rewrite history:
    // an empty destination must still be absent, while the only retry state must still be
    // exactly the same OID we are pushing. No different remote commit can be replaced.
    let (refspec, lease) =
        guarded_project_push(&plan.branch, &plan.expected_head, remote_has_branch);
    let args = [
        "push",
        "--no-follow-tags",
        "--recurse-submodules=no",
        lease.as_str(),
        "--",
        plan.push_endpoint.as_str(),
        refspec.as_str(),
    ];
    let out = git::command::run_timeout(dir, &args, timeout);
    if !out.ok() {
        return privacy::scrub_result(
            res(
                repo,
                Status::Failed,
                retain_remote_note(
                    format!(
                        "project publish failed: {}",
                        privacy::failure_reason_within(&out, &plan.push_endpoint, timeout)
                    ),
                    &plan.remote,
                    added_remote,
                ),
            )
            .git_says(&out.stderr),
            &plan.push_endpoint,
        );
    }

    // A raw confirmed OID is deliberately not a local branch ref, so `push -u` cannot attach
    // an upstream to it. Verify the exact remote write first, recheck that the reviewed local
    // branch is still unchanged and upstreamless, then configure that branch explicitly.
    let remote_ref = inspect_project_remote(
        dir,
        &plan.push_endpoint,
        &plan.branch,
        &plan.expected_head,
        timeout,
    );
    match remote_ref {
        Ok(true) => {}
        Ok(false) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Push returned success, but the remote branch is absent. Remote {} remains configured; refresh before retrying",
                    plan.remote
                ),
            )
            .git_says(&out.stderr)
        }
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Push returned success, but publication could not be verified ({reason}). Remote {} remains configured; refresh before retrying",
                    plan.remote
                ),
            )
            .git_says(&out.stderr)
        }
    }
    if let Err(reason) = remote_needs_add(dir, &plan.remote, &plan.remote_url).and_then(|needed| {
        if needed {
            Err(format!("remote {} disappeared after the push", plan.remote))
        } else {
            Ok(())
        }
    }) {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but local remote configuration changed before upstream setup ({reason}); refresh before retrying"
            ),
        );
    }
    if let Err(reason) = verify_unpublished_local(repo, &plan.branch, &plan.expected_head) {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but local state changed before upstream setup ({reason}). Remote {} remains configured; refresh before retrying",
                plan.remote
            ),
        );
    }
    let upstream = format!("{}/{}", plan.remote, plan.branch);
    if let Err(reason) = tracking_ref::record(dir, &plan.remote, &plan.branch, &plan.expected_head)
    {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but {reason}. Remote {} remains configured; refresh before retrying",
                plan.remote
            ),
        );
    }
    let set_upstream = git::command::run(
        dir,
        &[
            "branch",
            "--set-upstream-to",
            upstream.as_str(),
            "--",
            plan.branch.as_str(),
        ],
    );
    if !set_upstream.ok() {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but couldn't set upstream {}: {}. Remote {} remains configured; refresh before retrying",
                upstream,
                set_upstream.err_reason(),
                plan.remote
            ),
        );
    }

    let local = verify_published_local(repo, &plan.branch, &plan.remote, &plan.expected_head);
    let remote_ref = inspect_project_remote(
        dir,
        &plan.push_endpoint,
        &plan.branch,
        &plan.expected_head,
        timeout,
    );
    let verification = match (local, remote_ref) {
        (Err(reason), _) => Some(reason),
        (_, Err(reason)) => Some(reason),
        (Ok(()), Ok(false)) => Some("the remote branch is absent after push".to_string()),
        (Ok(()), Ok(true)) => None,
    };
    if let Some(reason) = verification {
        return res(
            repo,
            Status::Failed,
            format!(
                "Push returned success, but publication could not be verified ({reason}). Remote {} remains configured; refresh before retrying",
                plan.remote
            ),
        )
        .git_says(&out.stderr);
    }

    res(
        repo,
        Status::Pushed,
        format!(
            "Published {0} at {1} to {2} — it now tracks {2}/{0}",
            plan.branch,
            short_oid(&plan.expected_head),
            plan.remote
        ),
    )
    .head_oid(plan.expected_head)
}

fn guarded_project_push(
    branch: &str,
    expected_head: &str,
    remote_has_branch: bool,
) -> (String, String) {
    let destination_ref = format!("refs/heads/{branch}");
    let refspec = format!("{expected_head}:{destination_ref}");
    let lease = if remote_has_branch {
        format!("--force-with-lease={destination_ref}:{expected_head}")
    } else {
        format!("--force-with-lease={destination_ref}:")
    };
    (refspec, lease)
}

fn verify_unpublished_local(repo: &Repo, branch: &str, expected_head: &str) -> Result<(), String> {
    verify_local_checkout(repo, branch, expected_head)?;
    let dir = Path::new(&repo.path);
    if let Some((upstream, remote, remote_ref)) = current_upstream(dir, branch)? {
        return Err(format!(
            "{branch} already has upstream {upstream} ({remote}:{remote_ref}) — use Push"
        ));
    }
    // A half-written branch config does not appear as an upstream to for-each-ref, but
    // `push -u` would overwrite or complete it. Treat that ambiguity as existing state.
    for suffix in ["remote", "merge"] {
        let key = format!("branch.{branch}.{suffix}");
        if !config_values(dir, &key)?.is_empty() {
            return Err(format!(
                "{branch} already has partial upstream configuration ({key})"
            ));
        }
    }
    Ok(())
}

fn verify_published_local(
    repo: &Repo,
    branch: &str,
    remote: &str,
    expected_head: &str,
) -> Result<(), String> {
    verify_local_checkout(repo, branch, expected_head)?;
    let expected_local = format!("refs/remotes/{remote}/{branch}");
    let expected_remote = format!("refs/heads/{branch}");
    match current_upstream(Path::new(&repo.path), branch)? {
        Some((local_ref, actual_remote, remote_ref))
            if local_ref == expected_local
                && actual_remote == remote
                && remote_ref == expected_remote =>
        {
            let tracking_oid = git::rev::resolve_commit(Path::new(&repo.path), &expected_local)
                .map_err(|reason| format!("couldn't resolve upstream {expected_local}: {reason}"))?;
            if tracking_oid != expected_head {
                return Err(format!(
                    "upstream {expected_local} is at {}, not confirmed {}",
                    short_oid(&tracking_oid),
                    short_oid(expected_head)
                ));
            }
            Ok(())
        }
        Some((local_ref, actual_remote, remote_ref)) => Err(format!(
            "upstream is {local_ref} ({actual_remote}:{remote_ref}), not {expected_local} ({remote}:{expected_remote})"
        )),
        None => Err(format!("{branch} still has no upstream")),
    }
}

fn verify_local_checkout(repo: &Repo, branch: &str, expected_head: &str) -> Result<(), String> {
    let dir = Path::new(&repo.path);
    let top = git::command::run(dir, &["rev-parse", "--show-toplevel"]);
    if !top.ok() {
        return Err(format!(
            "couldn't verify the repository top-level: {}",
            top.err_reason()
        ));
    }
    if !same_dir(Path::new(top.text()), dir) {
        return Err(format!(
            "repository top-level changed from {} to {}",
            dir.display(),
            top.text()
        ));
    }

    let current = git::command::run(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    if !current.ok() {
        return match git::rev::resolve_commit(dir, "HEAD") {
            Ok(_) => Err("HEAD is detached; check out the branch before publishing".to_string()),
            Err(_) => Err("Repository has no commits yet; commit before publishing".to_string()),
        };
    }
    if current.text() != branch {
        return Err(format!(
            "checked-out branch is {}, not the confirmed {branch}",
            current.text()
        ));
    }
    let head = git::rev::resolve_commit(dir, "HEAD")
        .map_err(|reason| format!("couldn't resolve HEAD: {reason}"))?;
    if head != expected_head {
        return Err(format!(
            "{branch} moved from confirmed {} to {}",
            short_oid(expected_head),
            short_oid(&head)
        ));
    }
    Ok(())
}

fn current_upstream(dir: &Path, branch: &str) -> Result<Option<(String, String, String)>, String> {
    let branch_ref = format!("refs/heads/{branch}");
    let out = git::command::run(
        dir,
        &[
            "for-each-ref",
            "--format=%(upstream)%00%(upstream:remotename)%00%(upstream:remoteref)",
            branch_ref.as_str(),
        ],
    );
    if !out.ok() {
        return Err(format!(
            "couldn't read {branch}'s upstream: {}",
            out.err_reason()
        ));
    }
    let line = out.stdout.trim_end_matches(['\r', '\n']);
    let fields = line.split('\0').collect::<Vec<_>>();
    if fields.len() != 3 {
        return Err("git returned malformed upstream identity".to_string());
    }
    if fields.iter().all(|field| field.is_empty()) {
        return Ok(None);
    }
    if fields.iter().any(|field| field.is_empty()) {
        return Err("git returned incomplete upstream identity".to_string());
    }
    Ok(Some((
        fields[0].to_string(),
        fields[1].to_string(),
        fields[2].to_string(),
    )))
}

fn validate_remote_url(url: &str) -> Result<(), String> {
    if url.is_empty() || url.trim() != url || url.chars().any(char::is_control) {
        return Err("--remote-url must be a non-empty single-line URL".to_string());
    }
    // Git treats `<transport>::<address>` and unknown URL schemes as external remote
    // helpers (`git-remote-<transport>`). Project publishing accepts ordinary Git
    // transports and filesystem/scp spellings only; it never executes a helper selected by
    // a user-entered destination string.
    if selects_external_remote_helper(url) {
        return Err("--remote-url must not select an external Git remote helper".to_string());
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(
            scheme.as_str(),
            "http" | "https" | "ssh" | "git" | "file" | "git+ssh" | "ssh+git"
        ) {
            return Err("--remote-url uses an unsupported Git transport scheme".to_string());
        }
        let web = matches!(scheme.as_str(), "http" | "https");
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if let Some((userinfo, _)) = authority.rsplit_once('@') {
            if web || userinfo.contains(':') {
                return Err(
                    "--remote-url must not embed credentials; use Git's credential or SSH configuration"
                        .to_string(),
                );
            }
        }
        // Ordinary HTTP(S) Git endpoints need neither component. Reject both wholesale:
        // attempting to recognize only `token=` misses service-specific spellings such as
        // `auth=`, and either value would otherwise appear in Git's argv trace on failure.
        if web && (rest.contains('?') || rest.contains('#')) {
            return Err(
                "--remote-url must not include an HTTP query or fragment; use Git's credential configuration"
                    .to_string(),
            );
        }
        let query = rest
            .split_once('?')
            .map(|(_, query)| {
                query
                    .split('#')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
            })
            .unwrap_or_default();
        if [
            "token=",
            "access_token=",
            "password=",
            "signature=",
            "x-amz-credential=",
            "x-amz-signature=",
        ]
        .iter()
        .any(|marker| query.contains(marker))
        {
            return Err(
                "--remote-url must not embed credentials; use Git's credential or SSH configuration"
                    .to_string(),
            );
        }
    }
    Ok(())
}

fn selects_external_remote_helper(url: &str) -> bool {
    let Some((transport, _)) = url.split_once("::") else {
        return false;
    };
    // A slash makes the pair part of an ordinary absolute/relative path or URI, while an
    // earlier colon makes it part of an scp-style path. With neither, Git treats the whole
    // prefix as a helper transport name; do not maintain a narrower executable-name
    // allowlist here.
    !transport.is_empty() && !transport.contains(['/', '\\', ':'])
}

fn validate_remote_name(dir: &Path, remote: &str) -> Result<(), String> {
    if remote.is_empty() || remote.trim() != remote || remote.chars().any(char::is_control) {
        return Err("remote name must be a non-empty single-line name".to_string());
    }
    let probe_ref = format!("refs/remotes/{remote}/gitdash-project-publish");
    let out = git::command::run(dir, &["check-ref-format", probe_ref.as_str()]);
    if !out.ok() {
        return Err(format!("invalid remote name {remote}"));
    }
    Ok(())
}

/// Whether `remote add` is still needed. Existing names are recoverable only when every
/// configured fetch URL, and every explicit push URL if present, is exactly the reviewed URL.
fn remote_needs_add(dir: &Path, remote: &str, remote_url: &str) -> Result<bool, String> {
    if config_values(dir, "push.pushoption")?
        .iter()
        .any(|option| !option.is_empty())
    {
        return Err(
            "project publishing refuses configured push options; remove push.pushOption before publishing"
                .to_string(),
        );
    }
    let fetches = config_values(dir, &format!("remote.{remote}.fetch"))?;
    if !config_values(dir, &format!("remote.{remote}.vcs"))?.is_empty() {
        return Err(format!(
            "remote {remote} selects a custom VCS helper; remove that override before publishing"
        ));
    }
    if !config_values(dir, &format!("remote.{remote}.receivepack"))?.is_empty() {
        return Err(format!(
            "remote {remote} has a custom receive-pack; remove that override before publishing"
        ));
    }
    let pushurls = config_values(dir, &format!("remote.{remote}.pushurl"))?;
    let listed = git::command::run(dir, &["remote"]);
    if !listed.ok() {
        return Err(format!("couldn't list remotes: {}", listed.err_reason()));
    }
    let names = listed
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>();
    if names.iter().any(|name| *name != remote) {
        return Err(
            "project publishing requires no configured remote other than its reviewed destination"
                .to_string(),
        );
    }
    if !names.iter().any(|name| *name == remote) {
        if !fetches.is_empty() || !pushurls.is_empty() {
            return Err(format!(
                "remote {remote} has partial configuration; remove it before publishing"
            ));
        }
        // Preview URL rewrites before `remote add` writes anything. `git remote get-url`
        // does not treat command-scope remote.*.url as a configured remote, so read Git's
        // own merged config (including includes) and fail closed on any matching rewrite.
        reject_matching_url_rewrite(dir, remote, remote_url)?;
        return Ok(true);
    }
    let urls = config_values(dir, &format!("remote.{remote}.url"))?;
    if urls.is_empty() || urls.iter().any(|url| url != remote_url) {
        return Err(format!(
            "remote {remote} already exists with a different URL"
        ));
    }
    if pushurls.iter().any(|url| url != remote_url) {
        return Err(format!(
            "remote {remote} already exists with a different push URL"
        ));
    }
    let expected_fetch = format!("+refs/heads/*:refs/remotes/{remote}/*");
    if fetches.len() != 1 || fetches[0] != expected_fetch {
        return Err(format!(
            "remote {remote} has a nonstandard fetch refspec; restore its default branch-tracking refspec before publishing"
        ));
    }
    // `remote.<name>.url` is not the transport endpoint when a global or local
    // `url.*.pushInsteadOf` rewrite applies. Ask Git for the exact push URLs it would use;
    // the error deliberately never echoes them because a foreign config may contain secrets.
    let effective = git::command::run(dir, &["remote", "get-url", "--push", "--all", "--", remote]);
    validate_effective_push_urls(&effective, remote, remote_url)?;
    Ok(false)
}

fn validate_effective_push_urls(
    effective: &crate::git::output::Out,
    remote: &str,
    remote_url: &str,
) -> Result<(), String> {
    if !effective.ok() {
        return Err(format!(
            "couldn't resolve remote {remote}'s effective push URL: {}",
            effective.err_reason()
        ));
    }
    let urls = effective.stdout.lines().collect::<Vec<_>>();
    if urls.is_empty() || urls.iter().any(|url| *url != remote_url) {
        return Err(format!(
            "remote {remote}'s effective push URL differs from the reviewed URL (check pushurl and pushInsteadOf)"
        ));
    }
    Ok(())
}

fn reject_matching_url_rewrite(dir: &Path, remote: &str, remote_url: &str) -> Result<(), String> {
    for variable in ["pushinsteadof", "insteadof"] {
        let pattern = format!(r"^url\..*\.{variable}$");
        let out = git::command::run(dir, &["config", "--null", "--get-regexp", &pattern]);
        if out.code == 1 {
            continue;
        }
        if !out.ok() {
            return Err(format!(
                "couldn't inspect URL rewrite configuration: {}",
                out.err_reason()
            ));
        }
        for record in out.stdout.split_terminator('\0') {
            let Some((key, prefix)) = record.split_once('\n') else {
                return Err("git returned malformed URL rewrite configuration".to_string());
            };
            let lower = key.to_ascii_lowercase();
            let suffix = format!(".{variable}");
            if !lower.starts_with("url.") || !lower.ends_with(&suffix) {
                return Err("git returned malformed URL rewrite configuration".to_string());
            }
            if remote_url.starts_with(prefix) {
                let base = &key["url.".len()..key.len() - suffix.len()];
                let rewritten = format!("{base}{}", &remote_url[prefix.len()..]);
                if rewritten != remote_url {
                    return Err(format!(
                        "remote {remote}'s effective push URL differs from the reviewed URL (check pushurl and pushInsteadOf)"
                    ));
                }
            }
        }
    }
    Ok(())
}

fn config_values(dir: &Path, key: &str) -> Result<Vec<String>, String> {
    let out = git::command::run(dir, &["config", "--get-all", key]);
    if out.ok() {
        return Ok(out.stdout.lines().map(str::to_string).collect());
    }
    if out.code == 1 {
        return Ok(Vec::new());
    }
    Err(format!("couldn't read {key}: {}", out.err_reason()))
}

/// Inspect both the exact target branch and the remote's entire ordinary advertised ref set.
/// The exact query gives a useful head-mismatch refusal; the full query is the safety proof:
/// a generic URL may hold no refs, or only this one exact branch in a retry state.
fn inspect_project_remote(
    dir: &Path,
    push_endpoint: &str,
    branch: &str,
    expected_head: &str,
    timeout: u64,
) -> Result<bool, String> {
    let target_ref = format!("refs/heads/{branch}");
    let exact = git::command::run_timeout(
        dir,
        &[
            "ls-remote",
            "--heads",
            "--",
            push_endpoint,
            target_ref.as_str(),
        ],
        timeout,
    );
    if !exact.ok() {
        let reason = format!(
            "couldn't inspect remote branch {target_ref}: {}",
            privacy::failure_reason_within(&exact, push_endpoint, timeout)
        );
        return Err(reason);
    }
    let exact = parse_advertised_refs(&exact.stdout)?;
    let exact_present = match exact.as_slice() {
        [] => false,
        [(oid, name)] if name == &target_ref && oid == expected_head => true,
        [(oid, name)] if name == &target_ref => {
            return Err(format!(
                "remote branch {target_ref} is at {}, not confirmed {}",
                short_oid(oid),
                short_oid(expected_head)
            ))
        }
        _ => {
            return Err(format!(
                "remote returned an unexpected answer for exact branch {target_ref}"
            ))
        }
    };

    let all =
        git::command::run_timeout(dir, &["ls-remote", "--refs", "--", push_endpoint], timeout);
    if !all.ok() {
        let reason = format!(
            "couldn't prove the remote is empty: {}",
            privacy::failure_reason_within(&all, push_endpoint, timeout)
        );
        return Err(reason);
    }
    let all = parse_advertised_refs(&all.stdout)?;
    match all.as_slice() {
        [] if !exact_present => Ok(false),
        [(oid, name)] if name == &target_ref && oid == expected_head && exact_present => Ok(true),
        [(oid, name)] if name == &target_ref && oid == expected_head => Err(
            "remote refs changed while publication was being checked; refresh and retry"
                .to_string(),
        ),
        [(oid, name)] if name == &target_ref && oid != expected_head => Err(format!(
            "remote branch {target_ref} is at {}, not confirmed {}",
            short_oid(oid),
            short_oid(expected_head)
        )),
        [] => Err(
            "remote refs changed while publication was being checked; refresh and retry"
                .to_string(),
        ),
        refs => {
            let names = refs
                .iter()
                .take(3)
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Err(format!(
                "remote is not empty; it advertises unrelated ref{} {names}",
                if refs.len() == 1 { "" } else { "s" }
            ))
        }
    }
}

fn parse_advertised_refs(output: &str) -> Result<Vec<(String, String)>, String> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split_whitespace();
            let oid = fields.next().unwrap_or_default();
            let name = fields.next().unwrap_or_default();
            if oid.is_empty() || name.is_empty() || fields.next().is_some() {
                return Err("remote returned malformed advertised refs".to_string());
            }
            Ok((oid.to_string(), name.to_string()))
        })
        .collect()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn retain_remote_note(reason: String, remote: &str, added_remote: bool) -> String {
    if added_remote {
        format!("{reason}. Remote {remote} remains configured for a safe retry")
    } else {
        reason
    }
}

/// Keep the reviewed endpoint available to Git while preventing either Git's spelling or
/// the original URL from becoming interface copy. In particular, Git removes `file://`
/// before reporting a local transport failure, so exact-URL replacement alone is not a
/// complete boundary for filesystem remotes.
fn short_oid(oid: &str) -> String {
    oid.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::{publish_project, resolve_project_publish};
    use crate::domain::operation::Status;
    use crate::features::remotes::command::test_support::{project_fixture, repo_at, sh};
    use std::path::Path;

    fn file_url(path: &Path) -> String {
        let path = path
            .canonicalize()
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/");
        if path.starts_with('/') {
            format!("file://{path}")
        } else {
            format!("file:///{path}")
        }
    }

    fn refuse_every_push(remote: &Path) {
        let hook = remote.join("hooks/pre-receive");
        std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&hook).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&hook, permissions).unwrap();
        }
    }

    #[test]
    fn project_publish_adds_origin_pushes_exact_head_and_verifies_upstream() {
        let (root, local, up, head) = project_fixture("project-success");
        let url = up.to_str().unwrap();

        let result = publish_project(&repo_at(&local), "main", "origin", url, &head, 60);
        assert_eq!(result.status, Status::Pushed, "{}", result.message);
        assert_eq!(result.head_oid, head);
        assert_eq!(sh(&local, &["remote", "get-url", "origin"]), url);
        assert_eq!(
            sh(
                &local,
                &["for-each-ref", "--format=%(upstream)", "refs/heads/main"]
            ),
            "refs/remotes/origin/main"
        );
        assert_eq!(
            sh(
                &local,
                &["ls-remote", "--heads", "--", url, "refs/heads/main"]
            ),
            format!("{}\trefs/heads/main", result.head_oid)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_result_never_exposes_the_reviewed_file_url() {
        let (root, local, _up, head) = project_fixture("project-redacted-file-url");
        let secret_marker = "gitdash project-publish-secret-token";
        let remote = root.join(secret_marker).join("repo.git");
        std::fs::create_dir_all(&remote).unwrap();
        sh(&remote, &["init", "-q", "--bare", "-b", "main"]);
        refuse_every_push(&remote);
        let remote_url = file_url(&remote).replace(' ', "%20");

        let result = publish_project(&repo_at(&local), "main", "origin", &remote_url, &head, 60);

        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.git_says.is_some(),
            "fixture must exercise the Git transcript path"
        );
        let json = result.to_json();
        assert!(json.contains("<reviewed remote URL>"), "{json}");
        assert!(!json.contains(&remote_url), "exact URL leaked: {json}");
        assert!(!json.contains(secret_marker), "URL path leaked: {json}");
        assert!(
            !json.contains(&remote.display().to_string()),
            "Git's filesystem spelling leaked: {json}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_refuses_a_same_name_remote_with_a_different_url() {
        let (root, local, up, head) = project_fixture("project-remote-collision");
        let other = root.join("other.git");
        std::fs::create_dir_all(&other).unwrap();
        sh(&other, &["init", "-q", "--bare", "-b", "main"]);
        sh(
            &local,
            &["remote", "add", "origin", other.to_str().unwrap()],
        );

        let result = publish_project(
            &repo_at(&local),
            "main",
            "origin",
            up.to_str().unwrap(),
            &head,
            60,
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.message.contains("different URL"),
            "{}",
            result.message
        );
        assert_eq!(
            sh(&local, &["remote", "get-url", "origin"]),
            other.display().to_string()
        );
        assert_eq!(
            sh(&local, &["ls-remote", "--refs", "--", up.to_str().unwrap()]),
            ""
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_refuses_push_instead_of_redirecting_the_reviewed_url() {
        let (root, local, up, head) = project_fixture("project-push-instead-of");
        let other = root.join("redirected.git");
        std::fs::create_dir_all(&other).unwrap();
        sh(&other, &["init", "-q", "--bare", "-b", "main"]);
        let reviewed = up.to_str().unwrap();
        let rewrite_key = format!("url.{}.pushInsteadOf", other.display());
        sh(&local, &["config", &rewrite_key, reviewed]);

        let preview =
            resolve_project_publish(&repo_at(&local), "main", "origin", reviewed, &head, 60)
                .err()
                .expect("dry preflight must refuse the rewrite");
        assert!(preview.contains("effective push URL differs"), "{preview}");
        let result = publish_project(&repo_at(&local), "main", "origin", reviewed, &head, 60);
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.message.contains("effective push URL differs"),
            "{}",
            result.message
        );
        assert_eq!(
            sh(&local, &["remote"]),
            "",
            "dry preflight must refuse before remote add"
        );
        sh(&local, &["remote", "add", "origin", reviewed]);
        assert_eq!(
            sh(&local, &["remote", "get-url", "--push", "--all", "origin"]),
            other.display().to_string(),
            "the fixture must prove Git would push somewhere other than the reviewed URL"
        );
        assert_eq!(sh(&local, &["ls-remote", "--refs", "--", reviewed]), "");
        assert_eq!(
            sh(
                &local,
                &["ls-remote", "--refs", "--", other.to_str().unwrap()]
            ),
            ""
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_refuses_custom_push_behavior_before_network_write() {
        let (root, local, up, head) = project_fixture("project-receive-pack");
        let url = up.to_str().unwrap();
        sh(&local, &["remote", "add", "origin", url]);

        sh(&local, &["config", "remote.origin.vcs", "custom-helper"]);
        let error = resolve_project_publish(&repo_at(&local), "main", "origin", url, &head, 60)
            .err()
            .expect("custom VCS helper must be refused");
        assert!(error.contains("custom VCS helper"), "{error}");
        assert_eq!(sh(&local, &["ls-remote", "--refs", "--", url]), "");
        sh(&local, &["config", "--unset", "remote.origin.vcs"]);

        sh(
            &local,
            &["config", "remote.origin.receivepack", "custom-receive-pack"],
        );

        let error = resolve_project_publish(&repo_at(&local), "main", "origin", url, &head, 60)
            .err()
            .expect("custom receive-pack must be refused");

        assert!(error.contains("custom receive-pack"), "{error}");
        assert_eq!(sh(&local, &["ls-remote", "--refs", "--", url]), "");

        sh(&local, &["config", "--unset", "remote.origin.receivepack"]);
        sh(
            &local,
            &["config", "--add", "push.pushOption", "merge_request.create"],
        );
        let error = resolve_project_publish(&repo_at(&local), "main", "origin", url, &head, 60)
            .err()
            .expect("configured push options must be refused");
        assert!(error.contains("configured push options"), "{error}");
        assert_eq!(sh(&local, &["ls-remote", "--refs", "--", url]), "");

        sh(&local, &["config", "--unset-all", "push.pushOption"]);
        sh(
            &local,
            &[
                "config",
                "--replace-all",
                "remote.origin.fetch",
                "+refs/heads/*:refs/heads/*",
            ],
        );
        let error = resolve_project_publish(&repo_at(&local), "main", "origin", url, &head, 60)
            .err()
            .expect("a widened tracking refspec must be refused");
        assert!(error.contains("nonstandard fetch refspec"), "{error}");
        assert_eq!(sh(&local, &["ls-remote", "--refs", "--", url]), "");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_refuses_an_empty_prefix_url_rewrite_during_preflight() {
        let (root, local, up, head) = project_fixture("project-empty-url-rewrite");
        let other = root.join("redirected.git");
        std::fs::create_dir_all(&other).unwrap();
        sh(&other, &["init", "-q", "--bare", "-b", "main"]);
        let rewrite_key = format!("url.{}.pushInsteadOf", other.display());
        sh(&local, &["config", &rewrite_key, ""]);

        let error = resolve_project_publish(
            &repo_at(&local),
            "main",
            "origin",
            up.to_str().unwrap(),
            &head,
            60,
        )
        .err()
        .expect("an empty-prefix rewrite must be refused during dry preflight");

        assert!(error.contains("effective push URL differs"), "{error}");
        assert_eq!(sh(&local, &["remote"]), "");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_refuses_an_unrelated_configured_local_remote() {
        let (root, local, up, head) = project_fixture("project-other-local-remote");
        let other = root.join("other.git");
        std::fs::create_dir_all(&other).unwrap();
        sh(&other, &["init", "-q", "--bare", "-b", "main"]);
        sh(
            &local,
            &["remote", "add", "mirror", other.to_str().unwrap()],
        );

        let error = resolve_project_publish(
            &repo_at(&local),
            "main",
            "origin",
            up.to_str().unwrap(),
            &head,
            60,
        )
        .err()
        .expect("another local remote must be refused");

        assert!(error.contains("no configured remote other"), "{error}");
        assert_eq!(
            sh(&local, &["ls-remote", "--refs", "--", up.to_str().unwrap()]),
            ""
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_push_pins_the_source_oid_and_expected_old_remote_state() {
        let oid = "1111111111111111111111111111111111111111";

        let (create_refspec, create_lease) = super::guarded_project_push("main", oid, false);
        assert_eq!(
            create_refspec,
            format!("{oid}:refs/heads/main"),
            "the movable local branch must never be the pushed source"
        );
        assert_eq!(create_lease, "--force-with-lease=refs/heads/main:");

        let (retry_refspec, retry_lease) = super::guarded_project_push("main", oid, true);
        assert_eq!(retry_refspec, create_refspec);
        assert_eq!(
            retry_lease,
            format!("--force-with-lease=refs/heads/main:{oid}")
        );
    }

    #[test]
    fn project_publish_refuses_the_target_branch_at_a_different_oid() {
        let (root, local, up, head) = project_fixture("project-remote-head-changed");
        std::fs::write(local.join("second.txt"), "second\n").unwrap();
        sh(&local, &["add", "--", "second.txt"]);
        sh(&local, &["commit", "-qm", "second"]);
        let changed = sh(&local, &["rev-parse", "HEAD"]);
        sh(
            &local,
            &[
                "push",
                "-q",
                "--",
                up.to_str().unwrap(),
                "refs/heads/main:refs/heads/main",
            ],
        );
        sh(&local, &["reset", "--hard", &head]);

        let result = publish_project(
            &repo_at(&local),
            "main",
            "origin",
            up.to_str().unwrap(),
            &head,
            60,
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.message.contains("not confirmed"),
            "{}",
            result.message
        );
        assert!(
            result.message.contains(&changed[..12]),
            "{}",
            result.message
        );
        assert_eq!(sh(&local, &["remote"]), "", "no remote may be added");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_recovers_same_url_and_exact_remote_branch_before_upstream() {
        let (root, local, up, head) = project_fixture("project-retry");
        let url = up.to_str().unwrap();
        sh(&local, &["remote", "add", "origin", url]);
        sh(
            &local,
            &[
                "push",
                "-q",
                "--",
                "origin",
                "refs/heads/main:refs/heads/main",
            ],
        );
        assert_eq!(
            sh(
                &local,
                &["for-each-ref", "--format=%(upstream)", "refs/heads/main"]
            ),
            ""
        );

        let result = publish_project(&repo_at(&local), "main", "origin", url, &head, 60);
        assert_eq!(result.status, Status::Pushed, "{}", result.message);
        assert_eq!(
            sh(
                &local,
                &["for-each-ref", "--format=%(upstream)", "refs/heads/main"]
            ),
            "refs/remotes/origin/main"
        );

        let complete = publish_project(&repo_at(&local), "main", "origin", url, &head, 60);
        assert_eq!(complete.status, Status::Failed, "{}", complete.message);
        assert!(
            complete.message.contains("already has upstream"),
            "{}",
            complete.message
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_stops_when_local_head_changed_after_confirmation() {
        let (root, local, up, head) = project_fixture("project-local-head-changed");
        std::fs::write(local.join("later.txt"), "later\n").unwrap();
        sh(&local, &["add", "--", "later.txt"]);
        sh(&local, &["commit", "-qm", "later"]);

        let result = publish_project(
            &repo_at(&local),
            "main",
            "origin",
            up.to_str().unwrap(),
            &head,
            60,
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.message.contains("moved from confirmed"),
            "{}",
            result.message
        );
        assert_eq!(sh(&local, &["remote"]), "", "no remote may be added");
        assert_eq!(
            sh(&local, &["ls-remote", "--refs", "--", up.to_str().unwrap()]),
            ""
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_rejects_credentialed_url_before_git_sees_it() {
        let (root, local, _up, head) = project_fixture("project-credential-url");
        assert!(super::validate_remote_url("git@example.invalid:owner/project.git").is_ok());
        assert!(super::validate_remote_url("ssh://git@example.invalid/owner/project.git").is_ok());
        for url in [
            "https://token@example.invalid/owner/project.git",
            "https://example.invalid/owner/project.git?auth=secret",
            "https://example.invalid/owner/project.git#secret",
        ] {
            let result = publish_project(&repo_at(&local), "main", "origin", url, &head, 60);
            assert_eq!(result.status, Status::Failed, "{}", result.message);
            assert!(
                result.message.contains("credential")
                    || result.message.contains("query or fragment"),
                "{}",
                result.message
            );
            assert!(
                !result.message.contains(url),
                "credential-bearing URL leaked into the result"
            );
        }
        assert_eq!(sh(&local, &["remote"]), "", "no remote may be added");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_rejects_user_selected_remote_helpers_before_git_sees_them() {
        let (root, local, _up, head) = project_fixture("project-remote-helper-url");

        for url in [
            "ssh://git@[2001:db8::1]/owner/project.git",
            "https://[::1]/owner/project.git",
            "/tmp/owner/project::archive.git",
            "./owner/project::archive.git",
            "git@example.invalid:owner/project::archive.git",
        ] {
            assert!(
                super::validate_remote_url(url).is_ok(),
                "ordinary IPv6 and filesystem URLs must not look like remote helpers: {url}"
            );
        }

        for (url, expected) in [
            ("ext::sh -c dangerous", "external Git remote helper"),
            ("helper@name::address", "external Git remote helper"),
            (
                "custom://example.invalid/owner/project.git",
                "unsupported Git transport scheme",
            ),
        ] {
            let result = publish_project(&repo_at(&local), "main", "origin", url, &head, 60);
            assert_eq!(result.status, Status::Failed, "{}", result.message);
            assert!(result.message.contains(expected), "{}", result.message);
            assert!(
                !result.message.contains(url),
                "untrusted remote URL leaked into the result"
            );
        }

        assert_eq!(sh(&local, &["remote"]), "", "no remote may be added");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_refuses_any_unrelated_remote_branch_or_tag() {
        let (root, local, up, head) = project_fixture("project-nonempty-remote");
        let url = up.to_str().unwrap();
        sh(
            &local,
            &["push", "-q", "--", url, "refs/heads/main:refs/heads/other"],
        );
        sh(&local, &["tag", "v1"]);
        sh(
            &local,
            &["push", "-q", "--", url, "refs/tags/v1:refs/tags/v1"],
        );

        let result = publish_project(&repo_at(&local), "main", "origin", url, &head, 60);
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.message.contains("unrelated refs"),
            "{}",
            result.message
        );
        assert!(
            result.message.contains("refs/heads/other"),
            "{}",
            result.message
        );
        assert!(
            result.message.contains("refs/tags/v1"),
            "{}",
            result.message
        );
        assert_eq!(sh(&local, &["remote"]), "", "no remote may be added");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_publish_preflight_is_repeatable_and_writes_nothing() {
        let (root, local, up, head) = project_fixture("project-preview");
        let url = up.to_str().unwrap();
        for _ in 0..2 {
            let plan = resolve_project_publish(&repo_at(&local), "main", "origin", url, &head, 60)
                .expect("an empty remote is publishable");
            assert!(plan.add_remote);
            assert!(plan.preview().contains("advertises no refs"));
        }
        assert_eq!(sh(&local, &["remote"]), "", "dry preflight added a remote");
        assert_eq!(sh(&local, &["ls-remote", "--refs", "--", url]), "");
        let _ = std::fs::remove_dir_all(&root);
    }
}
