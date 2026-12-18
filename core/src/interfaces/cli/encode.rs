//! typed request → argv, for a program that runs this engine as a child process.
//!
//! The parser beside this file reads what is written here, and the tests hold the two together:
//! every request must come back from `parse` as it went in. Keeping both in one folder is what
//! lets a desktop client build requests without spelling a single flag.

use crate::application::request::{Command, ExpectedState};
use crate::domain::push_access::PushAccess;
use crate::features::changes::command::StageOpts;
use crate::features::changes::discard::contract::DiscardRecoveryMode;
use crate::features::history::command::{HistoryOpts, Op as HistoryOp, ResetMode, Resume};
use crate::features::remotes::model::RemoteRefExpectation;
use crate::features::stash::command::Action as StashAction;
use crate::features::worktrees::command::Op as WorktreeOp;
use crate::interfaces::cli::parse::parse;
use crate::support::path::expand_tilde;

/// What to do with a repository that has uncommitted changes when it is pulled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DirtyTree {
    /// Fetch it and leave it alone.
    #[default]
    Protect,
    /// Pull anyway and let Git refuse if the changes are in the way.
    Try,
    /// Stash, pull, and put the changes back.
    Stash,
}

/// One request from a desktop client.
///
/// What it does not mention — scan depth, timeouts, how many jobs — the engine takes from its own
/// defaults and environment, so a client cannot override a setting it does not know about.
#[derive(Clone, Debug)]
pub struct Request {
    pub roots: Vec<String>,
    pub scan_report: bool,
    pub repos: Vec<String>,
    pub command: Command,
    pub dirty_tree: DirtyTree,
    pub fetch_before_pull: bool,
    pub push_read_only: bool,
    pub dry_run: bool,
}

impl Request {
    pub fn new(roots: &[String], command: Command) -> Self {
        Self {
            roots: roots.to_vec(),
            scan_report: false,
            repos: Vec::new(),
            command,
            dirty_tree: DirtyTree::default(),
            fetch_before_pull: false,
            push_read_only: false,
            dry_run: false,
        }
    }

    pub fn on(mut self, repos: impl IntoIterator<Item = String>) -> Self {
        self.repos.extend(repos);
        self
    }

    /// The arguments, or why there are none for this request.
    ///
    /// What was written is read back before it leaves. A few commands are spelled by their lists
    /// alone, so discarding no paths would otherwise arrive as a plain pull.
    pub fn encode(&self) -> Result<Vec<String>, String> {
        let command = as_parsed(&self.command);
        let argv = self.write(&command);
        if parse(&argv)?.command != command {
            return Err("This request is incomplete, so nothing was run.".to_string());
        }
        Ok(argv)
    }

    fn write(&self, command: &Command) -> Vec<String> {
        let mut argv = Argv::default();
        for root in &self.roots {
            argv.value("--root", root);
        }
        argv.flag("--json");
        argv.switch("--scan-report", self.scan_report);
        argv.switch("-n", self.dry_run);
        match self.dirty_tree {
            DirtyTree::Protect => {}
            DirtyTree::Try => argv.flag("--pull-dirty"),
            DirtyTree::Stash => argv.flag("--auto-stash"),
        }
        argv.switch("--fetch-before-pull", self.fetch_before_pull);
        argv.switch("--push-read-only", self.push_read_only);
        for repo in &self.repos {
            argv.value("--repo", repo);
        }
        argv.command(command);
        argv.0
    }
}

/// The command with its paths spelled as the parser spells them, so that a trailing slash or a `~`
/// is not mistaken for an incomplete request.
fn as_parsed(command: &Command) -> Command {
    let mut command = command.clone();
    let trim = |path: &mut String| path.truncate(path.trim_end_matches('/').len());
    match &mut command {
        Command::Detail { path, .. }
        | Command::Diff { path, .. }
        | Command::Show { path, .. }
        | Command::Worktrees { path } => trim(path),
        Command::Interactive(plan)
        | Command::Pull(plan)
        | Command::Push(plan)
        | Command::Sync(plan) => {
            for state in plan {
                trim(&mut state.path);
            }
        }
        Command::Restore { manifest } => *manifest = expand_tilde(&manifest.to_string_lossy()),
        Command::Export { out }
        | Command::Report { out, .. }
        | Command::History {
            options: HistoryOpts { out, .. },
            ..
        } => {
            if let Some(out) = out {
                *out = expand_tilde(&out.to_string_lossy());
            }
        }
        _ => {}
    }
    command
}

#[derive(Default)]
struct Argv(Vec<String>);

impl Argv {
    fn flag(&mut self, flag: &str) {
        self.0.push(flag.to_string());
    }

    fn switch(&mut self, flag: &str, on: bool) {
        if on {
            self.flag(flag);
        }
    }

    fn value(&mut self, flag: &str, value: impl AsRef<str>) {
        self.flag(flag);
        self.0.push(value.as_ref().to_string());
    }

    fn option(&mut self, flag: &str, value: Option<impl AsRef<str>>) {
        if let Some(value) = value {
            self.value(flag, value);
        }
    }

    fn each(&mut self, flag: &str, values: &[String]) {
        for value in values {
            self.value(flag, value);
        }
    }

    fn command(&mut self, command: &Command) {
        match command {
            Command::Interactive(plan) => self.expected(plan),
            Command::Pull(plan) => {
                self.flag("--pull");
                self.expected(plan);
            }
            Command::Push(plan) => {
                self.flag("--push");
                self.expected(plan);
            }
            Command::Sync(plan) => {
                self.flag("--sync");
                self.expected(plan);
            }
            Command::Fetch => self.flag("--fetch-only"),
            Command::Checkout { branch } => self.value("--checkout", branch),
            Command::Probe => self.flag("--probe"),
            Command::RemoteCheck => self.flag("--remote-check"),
            Command::IgnorePaths => self.flag("--ignore-paths"),
            Command::Path { pattern } => self.value("--path", pattern),
            Command::Export { out } => {
                self.flag("--export");
                self.option("--out", out.as_ref().map(|path| path.to_string_lossy()));
            }
            Command::Restore { manifest } => self.value("--restore", manifest.to_string_lossy()),
            Command::Exec { args } => {
                // It takes every argument after it, so nothing may follow. It is the last thing
                // `encode` writes.
                self.flag("--exec");
                self.0.extend(args.iter().cloned());
            }
            Command::Detail { path, graph_limit } => {
                self.value("--detail", path);
                self.value("--graph-limit", graph_limit.to_string());
            }
            Command::Diff { path, options } => {
                self.value("--diff", path);
                self.switch("--diff-staged", options.staged);
                self.each("--diff-file", &options.files);
                self.value("--diff-context", options.context.to_string());
                self.value("--diff-max-bytes", options.max_bytes.to_string());
                self.option("--diff-rev", options.rev.as_ref());
            }
            Command::Show { path, sha } => {
                self.value("--show", path);
                self.value("--show-sha", sha);
            }
            Command::History { operation, options } => self.history(operation, options),
            Command::Worktrees { path } => self.value("--worktrees", path),
            Command::Worktree { operation, options } => {
                match operation {
                    WorktreeOp::Add(path) => self.value("--worktree-add", path),
                    WorktreeOp::Remove(path) => self.value("--worktree-remove", path),
                    WorktreeOp::Prune if options.apply => self.flag("--worktree-prune-apply"),
                    WorktreeOp::Prune => self.flag("--worktree-prune"),
                }
                self.option("--worktree-branch", options.branch.as_ref());
                self.option("--worktree-from", options.from.as_ref());
                self.switch("--worktree-force", options.force);
            }
            Command::Commit {
                message,
                stage,
                how,
            } => {
                // An amend with no message keeps the old one, and is spelled without --commit.
                if !(how.amend && message.is_empty()) {
                    self.value("--commit", message);
                }
                self.switch("--amend", how.amend);
                self.option("--expected-head", how.expected_head.as_ref());
                self.option("--expected-branch", how.expected_branch.as_ref());
                self.option("--expected-index", how.expected_index.as_ref());
                self.switch("--signoff", how.signoff);
                self.staging(stage);
            }
            Command::Stage { options } => self.staging(options),
            Command::Discard {
                paths,
                confirmation,
            } => {
                self.each("--discard", paths);
                if let Some(confirmation) = confirmation {
                    self.value("--confirm-discard", &confirmation.token);
                    self.switch(
                        "--discard-without-recovery",
                        matches!(confirmation.recovery_mode, DiscardRecoveryMode::Omit),
                    );
                }
            }
            Command::UndoDiscard {
                recovery_id,
                confirmation_token,
            } => {
                self.value("--undo-discard", recovery_id);
                self.option("--confirm-discard", confirmation_token.as_ref());
            }
            Command::ListDiscardRecoveries => self.flag("--list-discard-recoveries"),
            Command::DropDiscardRecovery {
                recovery_id,
                expected_recovery_oid,
            } => {
                self.value("--drop-discard-recovery", recovery_id);
                self.value("--expected-recovery-oid", expected_recovery_oid);
            }
            Command::Stash { options } => {
                self.value(
                    "--stash",
                    match options.action {
                        StashAction::List => "list",
                        StashAction::Push => "push",
                        StashAction::Apply => "apply",
                        StashAction::Pop => "pop",
                        StashAction::Drop => "drop",
                        StashAction::Clear => "clear",
                    },
                );
                self.option(
                    "--stash-index",
                    options.index.map(|index| index.to_string()),
                );
                self.option("--stash-sha", options.sha.as_ref());
                self.option("--stash-message", options.message.as_ref());
                self.switch("--include-untracked", options.include_untracked);
                self.switch("--stash-staged", options.staged);
                self.option(
                    "--expected-stashes",
                    options.expected.as_ref().map(|shas| shas.join(",")),
                );
            }
            Command::PublishBranch {
                name,
                remote,
                expected_local_oid,
                expected_remote,
            } => {
                self.value("--publish-branch", name);
                self.value("--expected-local-oid", expected_local_oid);
                match expected_remote {
                    RemoteRefExpectation::Absent => self.flag("--expect-remote-absent"),
                    RemoteRefExpectation::Exact(oid) => self.value("--expected-remote-oid", oid),
                }
                self.option("--to-remote", remote.as_ref());
            }
            Command::PublishProject {
                branch,
                remote,
                remote_url,
                expected_head,
            } => {
                self.value("--publish-project", branch);
                self.value("--remote-url", remote_url);
                self.value("--to-remote", remote);
                self.value("--expected-head", expected_head);
            }
            Command::DeleteRemoteBranch {
                name,
                expected_remote_oid,
            } => {
                self.value("--delete-remote-branch", name);
                self.value("--expected-remote-oid", expected_remote_oid);
            }
            Command::Trust => self.flag("--trust"),
            Command::FetchAllRemotes => self.flag("--fetch-all-remotes"),
            Command::Clone { url, into } => {
                self.value("--clone", url);
                if !into.is_empty() {
                    self.value("--clone-into", into);
                }
            }
            Command::PushAccess(access) => self.value(
                "--push-access",
                match access {
                    PushAccess::Unknown => "unknown",
                    PushAccess::Writable => "writable",
                    PushAccess::Readonly => "readonly",
                },
            ),
            Command::Prune { options } => {
                self.flag(if options.apply {
                    "--prune-apply"
                } else {
                    "--prune-branches"
                });
                self.switch("--no-remote-prune", !options.remote);
                self.value("--timeout", options.timeout.to_string());
            }
            Command::Report {
                all,
                with_diff,
                out,
            } => {
                self.flag("--report");
                self.switch("--report-all", *all);
                self.switch("--report-diff", *with_diff);
                self.option("--out", out.as_ref().map(|path| path.to_string_lossy()));
            }
        }
    }

    fn expected(&mut self, plan: &[ExpectedState]) {
        for state in plan {
            self.flag("--expected-state");
            self.0.extend(
                [
                    &state.path,
                    &state.branch,
                    &state.upstream,
                    &state.remote,
                    &state.remote_ref,
                    &state.head,
                    &state.target,
                ]
                .map(String::clone),
            );
        }
    }

    fn staging(&mut self, options: &StageOpts) {
        self.switch("--stage-all", options.all);
        self.switch("--stage-all-if-empty", options.all_if_empty);
        self.each("--stage", &options.stage);
        self.each("--unstage", &options.unstage);
        self.switch("--unstage-conflicted", options.allow_conflicted);
    }

    fn history(&mut self, operation: &HistoryOp, options: &HistoryOpts) {
        match operation {
            HistoryOp::CreateBranch(name) => self.value("--create-branch", name),
            HistoryOp::DeleteBranch(name) => self.value("--delete-branch", name),
            HistoryOp::RenameBranch(name) => self.value("--rename-branch", name),
            HistoryOp::CheckoutCommit(commit) => self.value("--checkout-commit", commit),
            HistoryOp::DeleteTag(name) => self.value("--delete-tag", name),
            HistoryOp::Archive(commit) => self.value("--archive", commit),
            HistoryOp::Resume(step) => self.value(
                "--resume",
                match step {
                    Resume::Continue => "continue",
                    Resume::Skip => "skip",
                    Resume::Abort => "abort",
                },
            ),
            HistoryOp::Tag(name) => self.value("--tag", name),
            HistoryOp::CherryPick(commit) => self.value("--cherry-pick", commit),
            HistoryOp::Revert(commit) => self.value("--revert", commit),
            HistoryOp::Merge(target) => self.value("--merge", target),
            HistoryOp::Rebase(target) => self.value("--rebase", target),
            HistoryOp::Reset(commit) => self.value("--reset", commit),
        }
        self.option("--at", options.at.as_ref());
        self.option("--to", options.to.as_ref());
        self.switch("--checkout-new", options.checkout);
        self.option("--tag-message", options.message.as_ref());
        self.option(
            "--out",
            options.out.as_ref().map(|path| path.to_string_lossy()),
        );
        self.option("--expected-branch", options.expected_branch.as_ref());
        self.option("--expected-upstream", options.expected_upstream.as_ref());
        self.option("--expected-head", options.expected_head.as_ref());
        self.option("--expected-target", options.expected_target.as_ref());
        self.option("--expected-operation", options.expected_operation.as_ref());
        self.switch("--force-delete", options.force);
        if options.mode != ResetMode::default() {
            self.value(
                "--reset-mode",
                match options.mode {
                    ResetMode::Soft => "soft",
                    ResetMode::Mixed => "mixed",
                    ResetMode::Hard => "hard",
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::request::DiscardConfirmation;
    use crate::features::branches::command::cleanup::PruneOpts;
    use crate::features::changes::command::CommitOpts;
    use crate::features::changes::query::diff::Opts as DiffOpts;
    use crate::features::stash::command::Opts as StashOpts;
    use crate::features::worktrees::command::WorktreeOpts;
    use std::path::PathBuf;

    const A: &str = "1111111111111111111111111111111111111111";
    const B: &str = "2222222222222222222222222222222222222222";

    fn text(value: &str) -> Option<String> {
        Some(value.to_string())
    }

    fn history(operation: HistoryOp) -> HistoryOpts {
        let mut options = HistoryOpts {
            at: None,
            to: None,
            checkout: false,
            message: None,
            out: None,
            expected_branch: None,
            expected_upstream: None,
            expected_head: None,
            expected_target: None,
            expected_operation: None,
            force: false,
            mode: ResetMode::default(),
        };
        match operation {
            HistoryOp::CreateBranch(_) => {
                options.at = text(A);
                options.checkout = true;
            }
            HistoryOp::DeleteBranch(_) => options.force = true,
            HistoryOp::RenameBranch(_) => options.to = text("after"),
            HistoryOp::Archive(_) => options.out = Some(PathBuf::from("/tmp/a b.zip")),
            HistoryOp::Resume(_) => options.expected_operation = text("rebase"),
            HistoryOp::Tag(_) => {
                options.at = text(A);
                options.message = text("first line\nsecond line");
            }
            HistoryOp::Merge(_) | HistoryOp::Rebase(_) => {
                options.expected_branch = text("main");
                options.expected_upstream = text("refs/remotes/origin/main");
                options.expected_head = text(A);
                options.expected_target = text(B);
            }
            HistoryOp::Reset(_) => {
                options.mode = ResetMode::Hard;
                options.expected_branch = text("main");
                options.expected_head = text(A);
            }
            HistoryOp::CherryPick(_) | HistoryOp::Revert(_) => {
                options.expected_branch = text("main");
                options.expected_head = text(A);
            }
            HistoryOp::CheckoutCommit(_) | HistoryOp::DeleteTag(_) => {}
        }
        options
    }

    fn plan() -> Vec<ExpectedState> {
        ["/code/one", "/code/two words"]
            .map(|path| ExpectedState {
                path: path.to_string(),
                branch: "main".to_string(),
                upstream: "refs/remotes/origin/main".to_string(),
                remote: "origin".to_string(),
                remote_ref: "refs/heads/main".to_string(),
                head: A.to_string(),
                target: B.to_string(),
            })
            .to_vec()
    }

    fn one_repository() -> Vec<Command> {
        let name = || "--not a flag".to_string();
        let mut commands: Vec<Command> = [
            HistoryOp::CreateBranch(name()),
            HistoryOp::DeleteBranch(name()),
            HistoryOp::RenameBranch(name()),
            HistoryOp::CheckoutCommit(name()),
            HistoryOp::DeleteTag(name()),
            HistoryOp::Archive(name()),
            HistoryOp::Resume(Resume::Continue),
            HistoryOp::Resume(Resume::Skip),
            HistoryOp::Resume(Resume::Abort),
            HistoryOp::Tag(name()),
            HistoryOp::CherryPick(name()),
            HistoryOp::Revert(name()),
            HistoryOp::Merge(name()),
            HistoryOp::Rebase(name()),
            HistoryOp::Reset(name()),
        ]
        .into_iter()
        .map(|operation| Command::History {
            options: history(operation.clone()),
            operation,
        })
        .collect();

        for (operation, apply) in [
            (WorktreeOp::Add("/tmp/new tree".to_string()), false),
            (WorktreeOp::Remove("/tmp/old".to_string()), false),
            (WorktreeOp::Prune, false),
            (WorktreeOp::Prune, true),
        ] {
            commands.push(Command::Worktree {
                operation,
                options: WorktreeOpts {
                    branch: text("topic"),
                    from: text("HEAD~1"),
                    force: true,
                    apply,
                },
            });
        }

        for (message, amend) in [("a\nb", false), ("", true), ("again", true), ("", false)] {
            commands.push(Command::Commit {
                message: message.to_string(),
                stage: StageOpts {
                    all_if_empty: true,
                    ..StageOpts::default()
                },
                how: CommitOpts {
                    amend,
                    expected_head: amend.then(|| A.to_string()),
                    expected_branch: amend.then(|| "main".into()),
                    expected_index: None,
                    signoff: true,
                },
            });
        }
        commands.push(Command::Stage {
            options: StageOpts {
                all: true,
                stage: vec!["a b".to_string(), "--c".to_string()],
                unstage: vec!["d".to_string()],
                allow_conflicted: true,
                ..StageOpts::default()
            },
        });

        for recovery_mode in [DiscardRecoveryMode::Create, DiscardRecoveryMode::Omit] {
            commands.push(Command::Discard {
                paths: vec!["a".to_string(), "b c".to_string()],
                confirmation: Some(DiscardConfirmation {
                    token: "token".to_string(),
                    recovery_mode,
                }),
            });
        }
        commands.extend([
            Command::Discard {
                paths: vec!["a".to_string()],
                confirmation: None,
            },
            Command::UndoDiscard {
                recovery_id: "id".to_string(),
                confirmation_token: None,
            },
            Command::UndoDiscard {
                recovery_id: "id".to_string(),
                confirmation_token: text("token"),
            },
            Command::ListDiscardRecoveries,
            Command::DropDiscardRecovery {
                recovery_id: "id".to_string(),
                expected_recovery_oid: A.to_string(),
            },
        ]);

        for action in [
            StashAction::List,
            StashAction::Push,
            StashAction::Apply,
            StashAction::Pop,
            StashAction::Drop,
            StashAction::Clear,
        ] {
            commands.push(Command::Stash {
                options: StashOpts {
                    action,
                    index: Some(0),
                    sha: text(A),
                    message: text("words"),
                    include_untracked: true,
                    staged: false,
                    expected: matches!(action, StashAction::Clear)
                        .then(|| vec![A.to_string(), B.to_string()]),
                },
            });
        }

        for (remote, expected_remote) in [
            (None, RemoteRefExpectation::Absent),
            (text("up"), RemoteRefExpectation::Exact(B.to_string())),
        ] {
            commands.push(Command::PublishBranch {
                name: "topic".to_string(),
                remote,
                expected_local_oid: A.to_string(),
                expected_remote,
            });
        }
        commands.extend([
            Command::PublishProject {
                branch: "main".to_string(),
                remote: "upstream".to_string(),
                remote_url: "git@github.com:owner/repo.git".to_string(),
                expected_head: A.to_string(),
            },
            Command::DeleteRemoteBranch {
                name: "origin/topic".to_string(),
                expected_remote_oid: A.to_string(),
            },
            Command::Trust,
            Command::FetchAllRemotes,
        ]);
        commands
    }

    fn any_repositories() -> Vec<Command> {
        vec![
            Command::Interactive(plan()),
            Command::Interactive(Vec::new()),
            Command::Pull(plan()),
            Command::Push(plan()),
            Command::Sync(plan()),
            Command::Fetch,
            Command::Checkout {
                branch: "topic".to_string(),
            },
            Command::Probe,
            Command::RemoteCheck,
            Command::IgnorePaths,
            Command::Path {
                pattern: "dash".to_string(),
            },
            Command::Export { out: None },
            Command::Export {
                out: Some(PathBuf::from("/tmp/list.tsv")),
            },
            Command::Restore {
                manifest: PathBuf::from("/tmp/list.tsv"),
            },
            Command::Exec {
                args: vec!["log".to_string(), "--json".to_string()],
            },
            Command::Detail {
                path: "/code/one".to_string(),
                graph_limit: 0,
            },
            Command::Diff {
                path: "/code/one".to_string(),
                options: DiffOpts {
                    staged: true,
                    files: vec!["a b".to_string()],
                    context: 0,
                    max_bytes: 64,
                    rev: text(A),
                },
            },
            Command::Show {
                path: "/code/one".to_string(),
                sha: A.to_string(),
            },
            Command::Worktrees {
                path: "/code/one".to_string(),
            },
            Command::Clone {
                url: "https://example.com/a.git".to_string(),
                into: String::new(),
            },
            Command::Clone {
                url: "https://example.com/a.git".to_string(),
                into: "b/c".to_string(),
            },
            Command::PushAccess(PushAccess::Unknown),
            Command::PushAccess(PushAccess::Writable),
            Command::PushAccess(PushAccess::Readonly),
            Command::Prune {
                options: PruneOpts {
                    apply: true,
                    remote: false,
                    timeout: 7,
                },
            },
            Command::Report {
                all: true,
                with_diff: true,
                out: Some(PathBuf::from("/tmp/report.json")),
            },
        ]
    }

    fn comes_back(request: &Request) {
        let argv = request
            .encode()
            .unwrap_or_else(|error| panic!("{:?}: {error}", request.command));
        let parsed = parse(&argv).unwrap_or_else(|error| panic!("{argv:?}: {error}"));
        assert_eq!(parsed.command, request.command, "{argv:?}");
        assert_eq!(parsed.repos, request.repos, "{argv:?}");
        assert_eq!(
            parsed.roots,
            request.roots.iter().map(PathBuf::from).collect::<Vec<_>>(),
            "{argv:?}"
        );
        assert!(parsed.json, "{argv:?}");
        assert_eq!(parsed.dry_run, request.dry_run, "{argv:?}");
        assert_eq!(parsed.fetch_before_pull, request.fetch_before_pull);
        assert_eq!(parsed.push_read_only, request.push_read_only, "{argv:?}");
        assert_eq!(
            (parsed.pull_dirty, parsed.auto_stash),
            match request.dirty_tree {
                DirtyTree::Protect => (false, false),
                DirtyTree::Try => (true, false),
                DirtyTree::Stash => (false, true),
            },
            "{argv:?}"
        );
    }

    #[test]
    fn every_command_comes_back_from_the_parser_as_it_went_in() {
        let roots = ["/code".to_string(), "/more code".to_string()];
        for command in one_repository() {
            comes_back(&Request::new(&roots, command).on(["/code/one".to_string()]));
        }
        for command in any_repositories() {
            let repos = plan().into_iter().map(|state| state.path);
            comes_back(&Request::new(&roots, command).on(repos));
        }
    }

    #[test]
    fn the_policies_beside_a_command_come_back_too() {
        let mut pull = Request::new(&["/code".into()], Command::Pull(plan()))
            .on(plan().into_iter().map(|s| s.path));
        pull.fetch_before_pull = true;
        comes_back(&pull);
        if let Command::Pull(expected) = &mut pull.command {
            expected[0].target.clear();
        }
        comes_back(&pull);
        for dirty_tree in [DirtyTree::Protect, DirtyTree::Try, DirtyTree::Stash] {
            let request = Request::new(&["/code".to_string()], Command::Sync(Vec::new()))
                .on(["/code/one".to_string()]);
            comes_back(&Request {
                dirty_tree,
                push_read_only: true,
                dry_run: true,
                ..request
            });
        }
    }

    #[test]
    fn a_request_leaves_the_engines_own_settings_alone() {
        let argv = Request::new(&["/code".to_string()], Command::Interactive(Vec::new())).encode();
        assert_eq!(argv.unwrap(), ["--root", "/code", "--json"]);
    }

    #[test]
    fn a_path_may_be_spelled_the_way_a_person_types_it() {
        let detail = |path: &str| Command::Detail {
            path: path.to_string(),
            graph_limit: 100,
        };
        let request = Request::new(&[], detail("/code/one/"));
        let read = parse(&request.encode().unwrap()).unwrap();
        assert_eq!(read.command, detail("/code/one"));

        let manifest = PathBuf::from("~/repos.tsv");
        assert!(Request::new(&[], Command::Restore { manifest })
            .encode()
            .is_ok());
    }

    #[test]
    fn a_request_the_engine_would_read_differently_never_leaves() {
        for command in [
            Command::Discard {
                paths: Vec::new(),
                confirmation: None,
            },
            Command::Stage {
                options: StageOpts::default(),
            },
        ] {
            let request =
                Request::new(&["/code".to_string()], command).on(["/code/one".to_string()]);
            assert!(request.encode().is_err(), "{:?}", request.command);
        }
    }
}
