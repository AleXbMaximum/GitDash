//! argv → typed application invocation.
//!
//! Hand-written rather than clap, on the same zero-dependency arithmetic: the set of
//! arguments is fixed and no subcommand completion is needed, so one match loop suffices,
//! and what it saves is a tree of twenty-odd transitive dependencies.

use crate::application::request::{
    env_num, Command, DiscardConfirmation, ExpectedState, Invocation,
};
use crate::domain::push_access::PushAccess;
use crate::features::branches::command::cleanup::PruneOpts;
use crate::features::changes::{
    command::{CommitOpts, StageOpts},
    discard::contract::DiscardRecoveryMode,
    query::diff::Opts as DiffOpts,
};
use crate::features::remotes::model::RemoteRefExpectation;
use crate::features::{history, stash, worktrees};
use crate::support::{path, pool};
use std::path::PathBuf;

/// Parser-only state. Flags may arrive in any order, so this draft temporarily records
/// them independently. `finalize` consumes it and is the only doorway into the application:
/// after that point every action-specific value lives inside its `Command` variant.
enum DraftCommand {
    Interactive,
    Pull,
    Push,
    Sync,
    Fetch,
    Checkout(String),
    Probe,
    RemoteCheck,
    IgnorePaths,
    Path(String),
    Export,
    Restore(PathBuf),
    Exec(Vec<String>),
    Detail(String),
    Diff(String),
    Show(String),
    History(history::command::Op),
    Worktrees(String),
    Worktree(worktrees::command::Op),
    Commit(String),
    Stage,
    Discard,
    UndoDiscard(String),
    ListDiscardRecoveries,
    DropDiscardRecovery(String),
    Stash(stash::command::Action),
    PublishBranch(String),
    PublishProject(String),
    DeleteRemoteBranch(String),
    Trust,
    FetchAllRemotes,
    Clone(String),
    PushAccess(PushAccess),
    Prune,
    Report,
}

struct Draft {
    /// The invocation-wide settings, held in their final shape: no parse arm transforms one,
    /// so `finalize` moves this out whole rather than copying field by field.
    base: Invocation,
    graph_limit: usize,
    command: DraftCommand,
    stage_all: bool,
    stage_all_if_empty: bool,
    stage: Vec<String>,
    unstage: Vec<String>,
    unstage_conflicted: bool,
    discard_paths: Vec<String>,
    discard_confirmation_token: Option<String>,
    discard_without_recovery: bool,
    discard_requested: bool,
    undo_discard_requested: bool,
    recovery_inventory_requested: bool,
    recovery_drop_requested: bool,
    amend: bool,
    signoff: bool,
    diff_staged: bool,
    diff_files: Vec<String>,
    diff_context: usize,
    diff_max_bytes: usize,
    diff_rev: Option<String>,
    stash_index: Option<usize>,
    stash_sha: Option<String>,
    stash_message: Option<String>,
    include_untracked: bool,
    stash_staged: bool,
    expected_stashes: Option<Vec<String>>,
    show_sha: Option<String>,
    at_sha: Option<String>,
    rename_to: Option<String>,
    checkout_new: bool,
    publish_remote: Option<String>,
    remote_url: Option<String>,
    clone_into: Option<String>,
    tag_message: Option<String>,
    expected_branch: Option<String>,
    expected_upstream: Option<String>,
    expected_head: Option<String>,
    expected_index: Option<String>,
    expected_local_oid: Option<String>,
    expected_remote_oid: Option<String>,
    expect_remote_absent: bool,
    expected_recovery_oid: Option<String>,
    expected_target: Option<String>,
    expected_states: Vec<ExpectedState>,
    expected_operation: Option<String>,
    force_delete: bool,
    reset_mode: history::command::ResetMode,
    worktree_branch: Option<String>,
    worktree_from: Option<String>,
    worktree_force: bool,
    worktree_prune_apply: bool,
    prune_apply: bool,
    prune_remote: bool,
    report_all: bool,
    report_diff: bool,
    out: Option<PathBuf>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            base: Invocation::default(),
            graph_limit: env_num("GITDASH_GRAPH_LIMIT", 100),
            command: DraftCommand::Interactive,
            stage_all: false,
            stage_all_if_empty: false,
            stage: Vec::new(),
            unstage: Vec::new(),
            unstage_conflicted: false,
            discard_paths: Vec::new(),
            discard_confirmation_token: None,
            discard_without_recovery: false,
            discard_requested: false,
            undo_discard_requested: false,
            recovery_inventory_requested: false,
            recovery_drop_requested: false,
            amend: false,
            signoff: false,
            diff_staged: false,
            diff_files: Vec::new(),
            diff_context: 3,
            diff_max_bytes: 200_000,
            diff_rev: None,
            stash_index: None,
            stash_sha: None,
            stash_message: None,
            include_untracked: false,
            stash_staged: false,
            expected_stashes: None,
            show_sha: None,
            at_sha: None,
            rename_to: None,
            checkout_new: false,
            publish_remote: None,
            remote_url: None,
            clone_into: None,
            tag_message: None,
            expected_branch: None,
            expected_upstream: None,
            expected_head: None,
            expected_index: None,
            expected_local_oid: None,
            expected_remote_oid: None,
            expect_remote_absent: false,
            expected_recovery_oid: None,
            expected_target: None,
            expected_states: Vec::new(),
            expected_operation: None,
            force_delete: false,
            reset_mode: history::command::ResetMode::default(),
            worktree_branch: None,
            worktree_from: None,
            worktree_force: false,
            worktree_prune_apply: false,
            prune_apply: false,
            prune_remote: true,
            report_all: false,
            report_diff: false,
            out: None,
        }
    }
}

pub fn parse(argv: &[String]) -> Result<Invocation, String> {
    let mut o = Draft::default();
    let mut i = 0;
    let mut seen_root = false;

    // Take the next argument as a value; if it is missing, error rather than silently
    // treating it as an empty string
    macro_rules! val {
        ($flag:expr) => {{
            i += 1;
            match argv.get(i) {
                Some(v) => v.clone(),
                None => return Err(format!("{} needs a value", $flag)),
            }
        }};
    }

    while i < argv.len() {
        let arg = argv[i].as_str();
        match arg {
            // Repeatable. The first one replaces the default rather than adding to it, or
            // every run would silently also scan ~/Code.
            "-r" | "--root" => {
                if !seen_root {
                    o.base.roots.clear();
                    seen_root = true;
                }
                o.base.roots.push(path::expand_tilde(&val!("--root")));
            }
            "-d" | "--max-depth" => {
                o.base.max_depth = val!("--max-depth")
                    .parse()
                    .map_err(|_| "--max-depth needs a number".to_string())?
            }
            "--graph-limit" => {
                o.graph_limit = val!("--graph-limit")
                    .parse()
                    .map_err(|_| "--graph-limit needs a number (0 for every commit)".to_string())?
            }
            "-t" | "--timeout" => {
                o.base.timeout = val!("--timeout")
                    .parse()
                    .map_err(|_| "--timeout needs a number".to_string())?
            }
            "-n" | "--dry-run" => o.base.dry_run = true,
            "-y" | "--yes" => o.base.assume_yes = true,
            "--pull-dirty" => o.base.pull_dirty = true,
            "--auto-stash" => o.base.auto_stash = true,
            "--fetch-before-pull" => o.base.fetch_before_pull = true,
            "--push-read-only" => o.base.push_read_only = true,
            "--no-push-access-probe" => o.base.push_access_probe = false,
            "--push-access" => {
                let v = val!("--push-access");
                let access = PushAccess::parse(&v)
                    .ok_or_else(|| format!("unknown push access: {v} (auto|readonly|writable)"))?;
                o.command = DraftCommand::PushAccess(access);
            }
            "--notify" => o.base.notify = true,
            "--trace-git" => o.base.trace_git = true,
            "-q" | "--quiet" => o.base.quiet = true,
            "--json" => o.base.json = true,
            "--scan-report" => o.base.scan_report = true,
            "--repo" => o
                .base
                .repos
                .push(val!("--repo").trim_end_matches('/').to_string()),
            // pull is the default action anyway, but being able to spell it out reads
            // better when an agent assembles a command line
            "--pull" => o.command = DraftCommand::Pull,
            "--push" => o.command = DraftCommand::Push,
            "--sync" => o.command = DraftCommand::Sync,
            "--fetch-only" => o.command = DraftCommand::Fetch,
            "--checkout" => o.command = DraftCommand::Checkout(val!("--checkout")),
            // --repo had only ever meant "write" (give it and something happens), with no
            // way to say "just re-read these few". Filesystem watching asks for state
            // several times a minute and cannot go down that road.
            "--probe" => {
                o.command = DraftCommand::Probe;
                o.base.json = true;
            }
            // Reaches the network yet counts as a read path, and the distinction is the
            // whole point of it: ls-remote downloads nothing and writes nothing, so unlike
            // --fetch-only this is safe to point anywhere and never disturbs a watcher
            "--remote-check" => {
                o.command = DraftCommand::RemoteCheck;
                o.base.json = true;
            }
            // What the file watcher must respect. Its own command rather than a flag on
            // --probe because asking costs about ten times a plain status, and the answer is
            // only needed when a watch is built
            "--ignore-paths" => {
                o.command = DraftCommand::IgnorePaths;
                o.base.json = true;
            }
            // The output is to be fed to `cd`, one bare path per line, so json must not be
            // switched on here out of habit
            "--path" => o.command = DraftCommand::Path(val!("--path")),

            "--export" => o.command = DraftCommand::Export,
            "--restore" => {
                o.command = DraftCommand::Restore(path::expand_tilde(&val!("--restore")))
            }

            // **Every** argument after it belongs to it, so --exec must come last. This is
            // the usual convention among tools of this kind, and the only way to pass
            // `log -1 --oneline` without quoting it.
            "--exec" => {
                let rest: Vec<String> = argv[i + 1..].to_vec();
                if rest.is_empty() {
                    return Err("--exec needs a git command, e.g. --exec status --short".into());
                }
                o.command = DraftCommand::Exec(rest);
                break;
            }
            "--detail" => {
                o.command =
                    DraftCommand::Detail(val!("--detail").trim_end_matches('/').to_string());
                o.base.json = true;
            }
            "--show" => {
                o.command = DraftCommand::Show(val!("--show").trim_end_matches('/').to_string());
                o.base.json = true;
            }
            "--show-sha" => o.show_sha = Some(val!("--show-sha")),

            "--create-branch" => {
                o.command = DraftCommand::History(history::command::Op::CreateBranch(val!(
                    "--create-branch"
                )))
            }
            "--delete-branch" => {
                o.command = DraftCommand::History(history::command::Op::DeleteBranch(val!(
                    "--delete-branch"
                )))
            }
            "--rename-branch" => {
                o.command = DraftCommand::History(history::command::Op::RenameBranch(val!(
                    "--rename-branch"
                )))
            }
            "--to" => o.rename_to = Some(val!("--to")),
            "--checkout-new" => o.checkout_new = true,
            "--publish-branch" => o.command = DraftCommand::PublishBranch(val!("--publish-branch")),
            "--publish-project" => {
                o.command = DraftCommand::PublishProject(val!("--publish-project"))
            }
            "--to-remote" => o.publish_remote = Some(val!("--to-remote")),
            "--remote-url" => o.remote_url = Some(val!("--remote-url")),
            "--delete-remote-branch" => {
                o.command = DraftCommand::DeleteRemoteBranch(val!("--delete-remote-branch"))
            }
            "--fetch-all-remotes" => o.command = DraftCommand::FetchAllRemotes,
            "--trust" => o.command = DraftCommand::Trust,
            "--clone" => o.command = DraftCommand::Clone(val!("--clone")),
            "--clone-into" => o.clone_into = Some(val!("--clone-into")),
            "--force-delete" => o.force_delete = true,
            "--tag" => o.command = DraftCommand::History(history::command::Op::Tag(val!("--tag"))),
            "--tag-message" => o.tag_message = Some(val!("--tag-message")),
            "--delete-tag" => {
                o.command =
                    DraftCommand::History(history::command::Op::DeleteTag(val!("--delete-tag")))
            }
            "--checkout-commit" => {
                o.command = DraftCommand::History(history::command::Op::CheckoutCommit(val!(
                    "--checkout-commit"
                )))
            }
            "--archive" => {
                o.command = DraftCommand::History(history::command::Op::Archive(val!("--archive")))
            }
            "--at" => o.at_sha = Some(val!("--at")),
            "--cherry-pick" => {
                o.command =
                    DraftCommand::History(history::command::Op::CherryPick(val!("--cherry-pick")))
            }
            "--revert" => {
                o.command = DraftCommand::History(history::command::Op::Revert(val!("--revert")))
            }
            "--merge" => {
                o.command = DraftCommand::History(history::command::Op::Merge(val!("--merge")))
            }
            "--rebase" => {
                o.command = DraftCommand::History(history::command::Op::Rebase(val!("--rebase")))
            }
            "--expected-branch" => o.expected_branch = Some(val!("--expected-branch")),
            "--expected-upstream" => o.expected_upstream = Some(val!("--expected-upstream")),
            "--expected-index" => o.expected_index = Some(val!("--expected-index")),
            "--expected-head" => o.expected_head = Some(val!("--expected-head")),
            "--expected-local-oid" => o.expected_local_oid = Some(val!("--expected-local-oid")),
            "--expected-remote-oid" => o.expected_remote_oid = Some(val!("--expected-remote-oid")),
            "--expect-remote-absent" => o.expect_remote_absent = true,
            "--expected-target" => o.expected_target = Some(val!("--expected-target")),
            "--expected-state" => {
                o.expected_states.push(ExpectedState {
                    path: val!("--expected-state").trim_end_matches('/').to_string(),
                    branch: val!("--expected-state"),
                    upstream: val!("--expected-state"),
                    remote: val!("--expected-state"),
                    remote_ref: val!("--expected-state"),
                    head: val!("--expected-state"),
                    target: val!("--expected-state"),
                });
            }
            "--reset" => {
                o.command = DraftCommand::History(history::command::Op::Reset(val!("--reset")))
            }
            // The stopped operation is never named here: git's markers decide, immediately
            // before acting. `--expected-operation` is how a confirmation says which one it
            // was written about.
            "--resume" => {
                let v = val!("--resume");
                let step = history::command::Resume::parse(&v)
                    .ok_or_else(|| format!("unknown resume step: {v} (continue|skip|abort)"))?;
                o.command = DraftCommand::History(history::command::Op::Resume(step));
            }
            "--expected-operation" => o.expected_operation = Some(val!("--expected-operation")),
            "--reset-mode" => {
                let v = val!("--reset-mode");
                o.reset_mode = history::command::ResetMode::parse(&v)
                    .ok_or_else(|| format!("unknown reset mode: {v} (soft|mixed|hard)"))?;
            }

            // The read path takes its repository as a value, like --detail and --diff; the
            // three operations take a --repo, like every other thing that writes.
            "--worktrees" => {
                o.command =
                    DraftCommand::Worktrees(val!("--worktrees").trim_end_matches('/').to_string());
                o.base.json = true;
            }
            "--worktree-add" => {
                o.command =
                    DraftCommand::Worktree(worktrees::command::Op::Add(val!("--worktree-add")))
            }
            "--worktree-branch" => o.worktree_branch = Some(val!("--worktree-branch")),
            "--worktree-from" => o.worktree_from = Some(val!("--worktree-from")),
            "--worktree-remove" => {
                o.command = DraftCommand::Worktree(worktrees::command::Op::Remove(val!(
                    "--worktree-remove"
                )))
            }
            "--worktree-force" => o.worktree_force = true,
            "--worktree-prune" => o.command = DraftCommand::Worktree(worktrees::command::Op::Prune),
            "--worktree-prune-apply" => {
                o.command = DraftCommand::Worktree(worktrees::command::Op::Prune);
                o.worktree_prune_apply = true;
            }

            "-j" | "--jobs" => {
                o.base.jobs = val!("--jobs")
                    .parse()
                    .map_err(|_| "--jobs needs a number".to_string())?
            }
            "--net-jobs" => {
                o.base.net_jobs = val!("--net-jobs")
                    .parse()
                    .map_err(|_| "--net-jobs needs a number".to_string())?
            }

            "--commit" => o.command = DraftCommand::Commit(val!("--commit")),
            "--amend" => o.amend = true,
            "--signoff" => o.signoff = true,
            "--stage-all" => o.stage_all = true,
            "--stage-all-if-empty" => o.stage_all_if_empty = true,
            "--stage" => o.stage.push(val!("--stage")),
            "--unstage" => o.unstage.push(val!("--unstage")),
            "--unstage-conflicted" => o.unstage_conflicted = true,
            "--discard" => {
                if !matches!(o.command, DraftCommand::Interactive | DraftCommand::Discard) {
                    return Err("--discard cannot be combined with another command".into());
                }
                o.discard_paths.push(val!("--discard"));
                o.discard_requested = true;
                o.command = DraftCommand::Discard;
                o.base.json = true;
            }
            "--undo-discard" => {
                o.command = DraftCommand::UndoDiscard(val!("--undo-discard"));
                o.undo_discard_requested = true;
                o.base.json = true;
            }
            "--list-discard-recoveries" => {
                o.command = DraftCommand::ListDiscardRecoveries;
                o.recovery_inventory_requested = true;
                o.base.json = true;
            }
            "--drop-discard-recovery" => {
                o.command = DraftCommand::DropDiscardRecovery(val!("--drop-discard-recovery"));
                o.recovery_drop_requested = true;
                o.base.json = true;
            }
            "--expected-recovery-oid" => {
                o.expected_recovery_oid = Some(val!("--expected-recovery-oid"));
            }
            "--confirm-discard" => {
                o.discard_confirmation_token = Some(val!("--confirm-discard"));
            }
            "--discard-without-recovery" => o.discard_without_recovery = true,

            "--diff" => {
                o.command = DraftCommand::Diff(val!("--diff").trim_end_matches('/').to_string());
                o.base.json = true;
            }
            "--diff-staged" => o.diff_staged = true,
            "--diff-file" => o.diff_files.push(val!("--diff-file")),
            "--diff-context" => {
                o.diff_context = val!("--diff-context")
                    .parse()
                    .map_err(|_| "--diff-context needs a number".to_string())?
            }
            "--diff-rev" => o.diff_rev = Some(val!("--diff-rev").to_string()),
            "--diff-max-bytes" => {
                o.diff_max_bytes = val!("--diff-max-bytes")
                    .parse()
                    .map_err(|_| "--diff-max-bytes needs a number".to_string())?
            }

            "--stash" => {
                let a = val!("--stash");
                let action = stash::command::Action::parse(&a).ok_or_else(|| {
                    format!("unknown stash action: {a} (list|push|apply|pop|drop|clear)")
                })?;
                o.command = DraftCommand::Stash(action);
                if matches!(action, stash::command::Action::List) {
                    o.base.json = true;
                }
            }
            "--stash-staged" => o.stash_staged = true,
            "--stash-sha" => o.stash_sha = Some(val!("--stash-sha")),
            "--stash-index" => {
                o.stash_index = Some(
                    val!("--stash-index")
                        .parse()
                        .map_err(|_| "--stash-index needs a number".to_string())?,
                )
            }
            "--stash-message" => o.stash_message = Some(val!("--stash-message")),
            "--expected-stashes" => {
                o.expected_stashes =
                    Some(stash::command::parse_expected(&val!("--expected-stashes"))?)
            }
            "--include-untracked" => o.include_untracked = true,

            "--prune-branches" => o.command = DraftCommand::Prune,
            "--prune-apply" => {
                o.command = DraftCommand::Prune;
                o.prune_apply = true;
            }
            "--no-remote-prune" => o.prune_remote = false,
            "--with-cleanup" => o.base.with_cleanup = true,

            "--report" => o.command = DraftCommand::Report,
            "--report-all" => {
                o.command = DraftCommand::Report;
                o.report_all = true;
            }
            "--report-diff" => {
                o.command = DraftCommand::Report;
                o.report_diff = true;
            }
            // expand_tilde like --root and --restore: a shell expands ~ before we ever see
            // it, but nothing does when the flag is built by a script, a launchd job, or the
            // app — and `~/list.tsv` then writes a directory literally called "~".
            "-o" | "--out" => o.out = Some(path::expand_tilde(&val!("--out"))),

            // An escape like --help rather than a command: it answers a question about
            // this installation, needs no root and no repository, and returning before any
            // of that is set up is what lets the app ask it with a bare argv.
            "--log-dir" => return Err("--log-dir".into()),
            "-h" | "--help" => return Err("--help".into()),
            "-V" | "--version" => return Err("--version".into()),
            other => return Err(format!("unknown option: {other}")),
        }
        i += 1;
    }

    // --amend without --commit is a commit that keeps its message, so it promotes to the
    // commit action with an empty message. It must be considered before the staging
    // promotion below: `--amend --stage-all` means "stage everything into the amended
    // commit", not a bare staging run.
    if matches!(o.command, DraftCommand::Interactive) && o.amend {
        o.command = DraftCommand::Commit(String::new());
    }

    // When --stage / --unstage appear alone they **are** the thing to be done; alongside
    // --commit they remain merely the step preceding a commit. The decision sits after the
    // loop because the order of flags should make no difference. It only promotes from the
    // default action: `--push --stage-all` is a meaningless thing to say, but it should not
    // quietly turn into a staging run either.
    if matches!(o.command, DraftCommand::Interactive)
        && (o.stage_all || !o.stage.is_empty() || !o.unstage.is_empty())
    {
        o.command = DraftCommand::Stage;
    }

    if (o.amend || o.signoff) && !matches!(o.command, DraftCommand::Commit(_)) {
        return Err(
            "--amend and --signoff describe a commit: use them with --commit <message>, or --amend alone to keep the message"
                .into(),
        );
    }
    if o.stage_all_if_empty && !matches!(o.command, DraftCommand::Commit(_)) {
        return Err(
            "--stage-all-if-empty describes a commit: use it with --commit <message>".into(),
        );
    }
    if o.stage_all_if_empty && (o.stage_all || !o.stage.is_empty() || !o.unstage.is_empty()) {
        return Err(
            "--stage-all-if-empty cannot be combined with --stage-all, --stage, or --unstage"
                .into(),
        );
    }
    // --amend replaces a branch tip, so it belongs under the same floor as the history
    // operations: one repository, on an explicit press. Plain --commit and --signoff stay
    // multi-repository — neither rewrites anything — which is what the --report-then-commit
    // agent flow is built on.
    if o.amend && o.base.repos.len() != 1 {
        return Err(
            "--amend rewrites a branch tip, so it works on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    if o.expected_stashes.is_some()
        && !matches!(
            o.command,
            DraftCommand::Stash(stash::command::Action::Clear)
        )
    {
        return Err("--expected-stashes only applies to --stash clear".into());
    }
    if o.stash_staged && o.include_untracked {
        return Err(
            "--stash-staged puts away only the index, so --include-untracked cannot join it; use only one"
                .into(),
        );
    }
    let renaming = matches!(
        o.command,
        DraftCommand::History(history::command::Op::RenameBranch(_))
    );
    if renaming && o.rename_to.is_none() {
        return Err("--rename-branch needs --to <new-name>".into());
    }
    if o.rename_to.is_some() && !renaming {
        return Err("--to only applies to --rename-branch".into());
    }
    if o.unstage_conflicted && o.unstage.is_empty() {
        return Err(
            "--unstage-conflicted describes an --unstage: give it the path to unstage".into(),
        );
    }
    let discarding = matches!(o.command, DraftCommand::Discard);
    let undoing_discard = matches!(o.command, DraftCommand::UndoDiscard(_));
    let listing_discard_recoveries = matches!(o.command, DraftCommand::ListDiscardRecoveries);
    let dropping_discard_recovery = matches!(o.command, DraftCommand::DropDiscardRecovery(_));
    if [
        o.discard_requested,
        o.undo_discard_requested,
        o.recovery_inventory_requested,
        o.recovery_drop_requested,
    ]
    .into_iter()
    .filter(|requested| *requested)
    .count()
        > 1
    {
        return Err("discard, undo, recovery inventory, and recovery drop are separate operations; use only one".into());
    }
    if o.discard_requested && !discarding {
        return Err("--discard cannot be combined with another command".into());
    }
    if o.undo_discard_requested && !undoing_discard {
        return Err("--undo-discard cannot be combined with another command".into());
    }
    if o.recovery_inventory_requested && !listing_discard_recoveries {
        return Err("--list-discard-recoveries cannot be combined with another command".into());
    }
    if o.recovery_drop_requested && !dropping_discard_recovery {
        return Err("--drop-discard-recovery cannot be combined with another command".into());
    }
    if o.discard_confirmation_token.is_some() && !discarding && !undoing_discard {
        return Err("--confirm-discard only applies to --discard or --undo-discard".into());
    }
    if o.discard_without_recovery && !discarding {
        return Err("--discard-without-recovery only applies to --discard".into());
    }
    if o.discard_without_recovery && o.discard_confirmation_token.is_none() {
        return Err(
            "--discard-without-recovery requires a reviewed --confirm-discard token".into(),
        );
    }
    if (discarding || undoing_discard) && o.base.repos.len() != 1 {
        return Err(
            "discard and undo work on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    if (listing_discard_recoveries || dropping_discard_recovery) && o.base.repos.len() != 1 {
        return Err(
            "discard recovery inventory and drop work on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    if discarding && o.discard_paths.is_empty() {
        return Err("--discard needs at least one exact path".into());
    }
    if matches!(&o.command, DraftCommand::UndoDiscard(id) if id.trim().is_empty()) {
        return Err("--undo-discard needs a non-empty recovery id".into());
    }
    if matches!(&o.command, DraftCommand::DropDiscardRecovery(id) if id.trim().is_empty()) {
        return Err("--drop-discard-recovery needs a non-empty recovery id".into());
    }
    if dropping_discard_recovery
        && o.expected_recovery_oid
            .as_ref()
            .is_none_or(|oid| oid.is_empty())
    {
        return Err("--drop-discard-recovery needs --expected-recovery-oid <oid>".into());
    }
    if o.expected_recovery_oid.is_some() && !dropping_discard_recovery {
        return Err("--expected-recovery-oid only applies to --drop-discard-recovery".into());
    }
    if o.discard_confirmation_token
        .as_ref()
        .is_some_and(|confirmation_token| confirmation_token.trim().is_empty())
    {
        return Err("--confirm-discard needs a non-empty confirmation token".into());
    }
    if o.checkout_new
        && !matches!(
            o.command,
            DraftCommand::History(history::command::Op::CreateBranch(_))
        )
    {
        return Err("--checkout-new only applies to --create-branch".into());
    }
    let publishing_project = matches!(o.command, DraftCommand::PublishProject(_));
    let publishing_branch = matches!(o.command, DraftCommand::PublishBranch(_));
    let deleting_remote_branch = matches!(o.command, DraftCommand::DeleteRemoteBranch(_));
    if o.publish_remote.is_some()
        && !matches!(
            o.command,
            DraftCommand::PublishBranch(_) | DraftCommand::PublishProject(_)
        )
    {
        return Err("--to-remote only applies to --publish-branch or --publish-project".into());
    }
    if o.remote_url.is_some() && !publishing_project {
        return Err("--remote-url only applies to --publish-project".into());
    }
    if let DraftCommand::PublishProject(branch) = &o.command {
        if branch.trim().is_empty() {
            return Err("--publish-project needs a non-empty branch name".into());
        }
        if o.remote_url.as_ref().map_or(true, |url| url.is_empty()) {
            return Err("--publish-project needs --remote-url <url>".into());
        }
        if o.expected_head.as_ref().map_or(true, |oid| oid.is_empty()) {
            return Err("--publish-project needs --expected-head <oid>".into());
        }
        if o.publish_remote
            .as_ref()
            .is_some_and(|remote| remote.trim().is_empty())
        {
            return Err("--to-remote needs a non-empty remote name".into());
        }
    }
    if publishing_branch {
        if o.expected_local_oid
            .as_ref()
            .map_or(true, |oid| oid.is_empty())
        {
            return Err("--publish-branch needs --expected-local-oid <oid>".into());
        }
        match (&o.expected_remote_oid, o.expect_remote_absent) {
            (Some(oid), false) if !oid.is_empty() => {}
            (None, true) => {}
            (Some(_), true) => {
                return Err(
                    "--expected-remote-oid and --expect-remote-absent are mutually exclusive"
                        .into(),
                )
            }
            _ => {
                return Err(
                    "--publish-branch needs either --expected-remote-oid <oid> or --expect-remote-absent"
                        .into(),
                )
            }
        }
    }
    if deleting_remote_branch {
        if o.expected_remote_oid
            .as_ref()
            .map_or(true, |oid| oid.is_empty())
        {
            return Err("--delete-remote-branch needs --expected-remote-oid <oid>".into());
        }
        if o.expect_remote_absent {
            return Err("--expect-remote-absent cannot describe a remote branch deletion".into());
        }
    }
    if o.expected_local_oid.is_some() && !publishing_branch {
        return Err("--expected-local-oid only applies to --publish-branch".into());
    }
    if o.expected_remote_oid.is_some() && !publishing_branch && !deleting_remote_branch {
        return Err(
            "--expected-remote-oid only applies to --publish-branch or --delete-remote-branch"
                .into(),
        );
    }
    if o.expect_remote_absent && !publishing_branch {
        return Err("--expect-remote-absent only applies to --publish-branch".into());
    }
    if o.expected_operation.is_some()
        && !matches!(
            o.command,
            DraftCommand::History(history::command::Op::Resume(_))
        )
    {
        return Err("--expected-operation only applies to --resume".into());
    }
    if o.tag_message.is_some()
        && !matches!(
            o.command,
            DraftCommand::History(history::command::Op::Tag(_))
        )
    {
        return Err("--tag-message only applies to --tag".into());
    }
    if matches!(
        o.command,
        DraftCommand::History(history::command::Op::Archive(_))
    ) && o.out.is_none()
    {
        return Err(
            "--archive needs -o <path> — the extension picks the format (.zip, .tar, .tar.gz)"
                .into(),
        );
    }
    // The same reasoning as the history operations: one remote-changing press names one
    // repository, or nothing runs. `--trust` is here for a stronger reason than the rest —
    // it grants Git trust in a directory belonging to another account, and a form of it that
    // could sweep a tree would turn one refusal into a blanket exemption nobody reviewed.
    if matches!(
        o.command,
        DraftCommand::PublishBranch(_)
            | DraftCommand::PublishProject(_)
            | DraftCommand::DeleteRemoteBranch(_)
            | DraftCommand::FetchAllRemotes
            | DraftCommand::Trust
    ) && o.base.repos.len() != 1
    {
        return Err(
            "--publish-branch, --publish-project, --delete-remote-branch, --fetch-all-remotes and --trust work on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    // The read-only record is the batch floor for push, so the flag that overrides it has to
    // be the press on one repository's own Push button. Without this a single argv could push
    // every read-only clone in the tree; the last-flag-wins command rule cannot catch that,
    // because the flag rides on an ordinary --push or --sync.
    if o.base.push_read_only && !matches!(o.command, DraftCommand::Push | DraftCommand::Sync) {
        return Err("--push-read-only only applies to --push or --sync".into());
    }
    if o.base.push_read_only && o.base.repos.len() != 1 {
        return Err(
            "--push-read-only overrides a clone's read-only record, so it works on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    if o.clone_into.is_some() && !matches!(o.command, DraftCommand::Clone(_)) {
        return Err("--clone-into only applies to --clone".into());
    }

    if o.base.pull_dirty && o.base.auto_stash {
        return Err(
            "--pull-dirty and --auto-stash choose different dirty-worktree policies; use only one"
                .into(),
        );
    }
    let guarded_history = matches!(
        o.command,
        DraftCommand::History(history::command::Op::Merge(_))
            | DraftCommand::History(history::command::Op::Rebase(_))
    );
    if (o.expected_upstream.is_some() || o.expected_target.is_some()) && !guarded_history {
        return Err(
            "--expected-upstream and --expected-target only apply to --merge or --rebase".into(),
        );
    }
    let moves_the_branch = guarded_history
        || matches!(
            o.command,
            DraftCommand::History(
                history::command::Op::Reset(_)
                    | history::command::Op::CherryPick(_)
                    | history::command::Op::Revert(_)
            )
        );
    if o.expected_index.is_some()
        && (!o.amend
            || o.stage_all
            || o.stage_all_if_empty
            || !o.stage.is_empty()
            || !o.unstage.is_empty())
    {
        return Err("--expected-index requires --amend without additional staging".into());
    }
    if o.expected_branch.is_some() && !moves_the_branch && !o.amend {
        return Err(
            "--expected-branch only applies to --amend, --merge, --rebase, --reset, --cherry-pick or --revert"
                .into(),
        );
    }
    if o.expected_head.is_some() && !moves_the_branch && !publishing_project && !o.amend {
        return Err(
            "--expected-head only applies to --amend, --merge, --rebase, --reset, --cherry-pick, --revert or --publish-project"
                .into(),
        );
    }
    if o.base.scan_report
        && (!o.base.json
            || !matches!(o.command, DraftCommand::Interactive)
            || !o.base.repos.is_empty())
    {
        return Err("--scan-report requires a --json directory scan".into());
    }
    if o.base.fetch_before_pull
        && (!matches!(o.command, DraftCommand::Pull) || o.expected_states.is_empty())
    {
        return Err("--fetch-before-pull requires --pull with --expected-state".into());
    }
    if !o.expected_states.is_empty()
        && !matches!(
            o.command,
            DraftCommand::Pull
                | DraftCommand::Push
                | DraftCommand::Sync
                | DraftCommand::Interactive
        )
    {
        return Err("--expected-state only applies to --pull, --push or --sync".into());
    }
    for state in &o.expected_states {
        if state.path.is_empty()
            || state.branch.is_empty()
            || state.upstream.is_empty()
            || state.remote.is_empty()
            || state.remote_ref.is_empty()
            || state.head.is_empty()
            // A direct pull may start without a tracking tip. The guard must
            // still match that absence exactly before fetching one.
            || (state.target.is_empty() && !o.base.fetch_before_pull)
        {
            return Err("--expected-state needs non-empty path, branch, local upstream ref, remote, remote ref, HEAD oid and target oid".into());
        }
    }

    // JSON mode is necessarily non-interactive: screen output yields to the JSON, and the
    // log is still written as usual
    if o.base.json {
        o.base.quiet = true;
        o.base.assume_yes = true;
    }
    if o.base.jobs == 0 {
        o.base.jobs = pool::default_jobs();
    }
    if o.base.net_jobs == 0 {
        o.base.net_jobs = pool::default_net_jobs();
    }
    // Clamped, not rejected: `-j 200` is a reasonable thing to ask for and the answer should
    // be "as many as this process can afford", not an error. What it must never be is the
    // number as given — a GUI-launched process on macOS gets 256 file descriptors, and every
    // job past the ceiling is a repository that silently vanishes from the scan.
    let ceiling = pool::max_jobs();
    o.base.jobs = o.base.jobs.min(ceiling);
    o.base.net_jobs = o.base.net_jobs.min(ceiling);
    if o.base.quiet && !o.base.assume_yes && !o.base.dry_run {
        return Err(
            "--quiet hides the confirmation list, so it only works together with -y".into(),
        );
    }
    // Without --repo, the bash version silently ignored --checkout (and then pulled every
    // repository); the Rust version at one point switched the **entire tree** in bulk.
    // Neither should exist: this is the single most far-reaching action in the whole tool,
    // and its target has to be explicit.
    if matches!(o.command, DraftCommand::Checkout(_)) && o.base.repos.is_empty() {
        return Err(
            "--checkout needs at least one --repo — without it every repository under the root would be switched"
                .into(),
        );
    }
    // Same reasoning as --checkout, one step milder: marking the entire tree read-only in
    // one keystroke is not a thing anybody means, and it would be silent afterwards — every
    // batch push would simply stop doing anything, with no error to explain it.
    if matches!(o.command, DraftCommand::PushAccess(_)) && o.base.repos.is_empty() {
        return Err(
            "--push-access needs at least one --repo — without it every repository under the root would be marked"
                .into(),
        );
    }
    // History operations rewrite exactly one repository's history on an explicit press;
    // a set of targets is never what anybody means
    if matches!(o.command, DraftCommand::History(_)) && o.base.repos.len() != 1 {
        return Err(
            "history operations (--merge/--rebase/--reset/--cherry-pick/--revert/--create-branch/--delete-branch/--rename-branch/--tag) work on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    // Same reasoning as the history operations: one repository, on an explicit press. There is
    // one extra reason here — a work tree is created *at a path*, and a second --repo would ask
    // for two of them at the same place.
    if matches!(o.command, DraftCommand::Worktree(_)) && o.base.repos.len() != 1 {
        return Err(
            "work-tree operations (--worktree-add/--worktree-remove/--worktree-prune) work on one repository at a time: pass exactly one --repo <path>"
                .into(),
        );
    }
    if matches!(o.command, DraftCommand::Show(_)) && o.show_sha.is_none() {
        return Err("--show needs --show-sha <sha>".into());
    }
    Ok(finalize(o))
}

fn finalize(o: Draft) -> Invocation {
    let command = match o.command {
        DraftCommand::Interactive => Command::Interactive(o.expected_states),
        DraftCommand::Pull => Command::Pull(o.expected_states),
        DraftCommand::Push => Command::Push(o.expected_states),
        DraftCommand::Sync => Command::Sync(o.expected_states),
        DraftCommand::Fetch => Command::Fetch,
        DraftCommand::Checkout(branch) => Command::Checkout { branch },
        DraftCommand::Probe => Command::Probe,
        DraftCommand::RemoteCheck => Command::RemoteCheck,
        DraftCommand::IgnorePaths => Command::IgnorePaths,
        DraftCommand::Path(pattern) => Command::Path { pattern },
        DraftCommand::Export => Command::Export { out: o.out },
        DraftCommand::Restore(manifest) => Command::Restore { manifest },
        DraftCommand::Exec(args) => Command::Exec { args },
        DraftCommand::Detail(path) => Command::Detail {
            path,
            graph_limit: o.graph_limit,
        },
        DraftCommand::Diff(path) => Command::Diff {
            path,
            options: DiffOpts {
                staged: o.diff_staged,
                files: o.diff_files,
                context: o.diff_context,
                max_bytes: o.diff_max_bytes,
                rev: o.diff_rev,
            },
        },
        DraftCommand::Show(path) => Command::Show {
            path,
            // Validation immediately above guarantees this invariant.
            sha: o.show_sha.expect("validated --show-sha"),
        },
        DraftCommand::History(operation) => Command::History {
            operation,
            options: history::command::HistoryOpts {
                at: o.at_sha,
                to: o.rename_to,
                checkout: o.checkout_new,
                message: o.tag_message,
                out: o.out,
                expected_branch: o.expected_branch,
                expected_upstream: o.expected_upstream,
                expected_head: o.expected_head,
                expected_target: o.expected_target,
                expected_operation: o.expected_operation,
                force: o.force_delete,
                mode: o.reset_mode,
            },
        },
        DraftCommand::Worktrees(path) => Command::Worktrees { path },
        DraftCommand::Worktree(operation) => Command::Worktree {
            operation,
            options: worktrees::command::WorktreeOpts {
                branch: o.worktree_branch,
                from: o.worktree_from,
                force: o.worktree_force,
                apply: o.worktree_prune_apply,
            },
        },
        DraftCommand::Commit(message) => Command::Commit {
            message,
            stage: StageOpts {
                all: o.stage_all,
                all_if_empty: o.stage_all_if_empty,
                stage: o.stage,
                unstage: o.unstage,
                allow_conflicted: o.unstage_conflicted,
            },
            how: CommitOpts {
                amend: o.amend,
                expected_branch: o.expected_branch,
                expected_index: o.expected_index,
                expected_head: o.expected_head,
                signoff: o.signoff,
            },
        },
        DraftCommand::Stage => Command::Stage {
            options: StageOpts {
                all: o.stage_all,
                all_if_empty: o.stage_all_if_empty,
                stage: o.stage,
                unstage: o.unstage,
                allow_conflicted: o.unstage_conflicted,
            },
        },
        DraftCommand::Discard => Command::Discard {
            paths: o.discard_paths,
            confirmation: o
                .discard_confirmation_token
                .map(|token| DiscardConfirmation {
                    token,
                    recovery_mode: if o.discard_without_recovery {
                        DiscardRecoveryMode::Omit
                    } else {
                        DiscardRecoveryMode::Create
                    },
                }),
        },
        DraftCommand::UndoDiscard(recovery_id) => Command::UndoDiscard {
            recovery_id,
            confirmation_token: o.discard_confirmation_token,
        },
        DraftCommand::ListDiscardRecoveries => Command::ListDiscardRecoveries,
        DraftCommand::DropDiscardRecovery(recovery_id) => Command::DropDiscardRecovery {
            recovery_id,
            expected_recovery_oid: o
                .expected_recovery_oid
                .expect("validated --expected-recovery-oid"),
        },
        DraftCommand::Stash(action) => Command::Stash {
            options: stash::command::Opts {
                action,
                index: o.stash_index,
                sha: o.stash_sha,
                message: o.stash_message,
                include_untracked: o.include_untracked,
                staged: o.stash_staged,
                expected: o.expected_stashes,
            },
        },
        DraftCommand::PublishBranch(name) => Command::PublishBranch {
            name,
            remote: o.publish_remote,
            expected_local_oid: o
                .expected_local_oid
                .expect("validated --expected-local-oid"),
            expected_remote: match o.expected_remote_oid {
                Some(oid) => RemoteRefExpectation::Exact(oid),
                None => RemoteRefExpectation::Absent,
            },
        },
        DraftCommand::PublishProject(branch) => Command::PublishProject {
            branch,
            remote: o.publish_remote.unwrap_or_else(|| "origin".to_string()),
            remote_url: o.remote_url.expect("validated --remote-url"),
            expected_head: o.expected_head.expect("validated --expected-head"),
        },
        DraftCommand::DeleteRemoteBranch(name) => Command::DeleteRemoteBranch {
            name,
            expected_remote_oid: o
                .expected_remote_oid
                .expect("validated --expected-remote-oid"),
        },
        DraftCommand::FetchAllRemotes => Command::FetchAllRemotes,
        DraftCommand::Trust => Command::Trust,
        DraftCommand::Clone(url) => Command::Clone {
            url,
            into: o.clone_into.unwrap_or_default(),
        },
        DraftCommand::PushAccess(access) => Command::PushAccess(access),
        DraftCommand::Prune => Command::Prune {
            options: PruneOpts {
                apply: o.prune_apply,
                remote: o.prune_remote,
                timeout: o.base.timeout,
            },
        },
        DraftCommand::Report => Command::Report {
            all: o.report_all,
            with_diff: o.report_diff,
            out: o.out,
        },
    };

    Invocation { command, ..o.base }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::application::request::Command;
    use crate::features::changes::discard::contract::DiscardRecoveryMode;
    use crate::features::remotes::model::RemoteRefExpectation;

    #[test]
    fn dirty_worktree_policies_are_mutually_exclusive_in_either_order() {
        for flags in [
            ["--pull-dirty", "--auto-stash"],
            ["--auto-stash", "--pull-dirty"],
        ] {
            let argv = flags
                .iter()
                .map(|flag| flag.to_string())
                .collect::<Vec<_>>();
            let error = parse(&argv)
                .err()
                .expect("the contradictory policies must be refused");
            assert!(error.contains("use only one"));
        }
    }

    #[test]
    fn action_specific_flags_are_owned_by_the_typed_command() {
        let argv = [
            "--diff",
            "/code/x",
            "--diff-staged",
            "--diff-file",
            "src/main.rs",
            "--diff-context",
            "7",
            "--diff-rev",
            "abc123",
            "--diff-max-bytes",
            "4096",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();

        let invocation = parse(&argv).expect("the typed diff request is valid");
        let Command::Diff { path, options } = invocation.command else {
            panic!("diff flags must finalize as a diff command");
        };
        assert_eq!(path, "/code/x");
        assert!(options.staged);
        assert_eq!(options.files, ["src/main.rs"]);
        assert_eq!(options.context, 7);
        assert_eq!(options.rev.as_deref(), Some("abc123"));
        assert_eq!(options.max_bytes, 4096);
    }

    #[test]
    fn project_publish_is_a_complete_guarded_single_repository_command() {
        let argv = [
            "--repo",
            "/code/new-project",
            "--publish-project",
            "main",
            "--remote-url",
            "git@example.invalid:owner/new-project.git",
            "--to-remote",
            "upstream",
            "--expected-head",
            "1111111111111111111111111111111111111111",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();

        let invocation = parse(&argv).expect("the guarded project publish is valid");
        let Command::PublishProject {
            branch,
            remote,
            remote_url,
            expected_head,
        } = invocation.command
        else {
            panic!("project publication must stay a typed command");
        };
        assert_eq!(branch, "main");
        assert_eq!(remote, "upstream");
        assert_eq!(remote_url, "git@example.invalid:owner/new-project.git");
        assert_eq!(expected_head, "1111111111111111111111111111111111111111");

        let default_remote = [
            "--repo",
            "/code/new-project",
            "--publish-project",
            "main",
            "--remote-url",
            "/srv/git/new-project.git",
            "--expected-head",
            "1111111111111111111111111111111111111111",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let Command::PublishProject { remote, .. } = parse(&default_remote).unwrap().command else {
            panic!("expected a project publish");
        };
        assert_eq!(remote, "origin");
    }

    #[test]
    fn project_publish_requires_its_url_head_and_exact_target() {
        for invalid in [
            vec![
                "--publish-project",
                "main",
                "--remote-url",
                "/srv/git/new.git",
                "--expected-head",
                "1111111111111111111111111111111111111111",
            ],
            vec![
                "--repo",
                "/code/a",
                "--repo",
                "/code/b",
                "--publish-project",
                "main",
                "--remote-url",
                "/srv/git/new.git",
                "--expected-head",
                "1111111111111111111111111111111111111111",
            ],
            vec![
                "--repo",
                "/code/a",
                "--publish-project",
                "main",
                "--expected-head",
                "1111111111111111111111111111111111111111",
            ],
            vec![
                "--repo",
                "/code/a",
                "--publish-project",
                "main",
                "--remote-url",
                "/srv/git/new.git",
            ],
        ] {
            let argv = invalid.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse(&argv).is_err(), "accepted {argv:?}");
        }
    }

    #[test]
    fn amend_alone_promotes_to_a_commit_that_keeps_its_message() {
        let argv = ["--repo", "/code/x", "--amend", "--stage-all"]
            .iter()
            .map(|arg| arg.to_string())
            .collect::<Vec<_>>();
        let invocation = parse(&argv).expect("--amend alone is a valid commit spelling");
        let Command::Commit {
            message,
            stage,
            how,
        } = invocation.command
        else {
            panic!("--amend must finalize as a commit, not a staging run");
        };
        assert_eq!(message, "", "an empty message means the old one is kept");
        assert!(stage.all, "--stage-all rides along into the amended commit");
        assert!(how.amend);
        assert!(!how.signoff);
    }

    #[test]
    fn staged_else_all_is_a_commit_only_index_plan() {
        let argv = [
            "--repo",
            "/code/x",
            "--commit",
            "message",
            "--stage-all-if-empty",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let invocation = parse(&argv).expect("the desktop commit scope is valid");
        let Command::Commit { stage, .. } = invocation.command else {
            panic!("--stage-all-if-empty must stay attached to the commit");
        };
        assert!(!stage.all);
        assert!(stage.all_if_empty);

        for invalid in [
            vec!["--stage-all-if-empty"],
            vec![
                "--repo",
                "/code/x",
                "--commit",
                "message",
                "--stage-all-if-empty",
                "--stage-all",
            ],
            vec![
                "--repo",
                "/code/x",
                "--commit",
                "message",
                "--stage-all-if-empty",
                "--stage",
                "one.txt",
            ],
        ] {
            let invalid = invalid.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse(&invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn discard_and_undo_are_guarded_single_repository_commands() {
        let argv = [
            "--repo",
            "/code/x",
            "--discard",
            "literal[1].txt",
            "--discard",
            "renamed old.txt",
            "--confirm-discard",
            "discard-v1:abc",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let invocation = parse(&argv).expect("discard owns exact paths and its confirmation token");
        assert!(
            invocation.json,
            "the response is a structured plan/receipt DTO"
        );
        let Command::Discard {
            paths,
            confirmation,
        } = invocation.command
        else {
            panic!("expected a discard command");
        };
        assert_eq!(paths, ["literal[1].txt", "renamed old.txt"]);
        let confirmation = confirmation.expect("confirmed discard owns its execution mode");
        assert_eq!(confirmation.token, "discard-v1:abc");
        assert_eq!(confirmation.recovery_mode, DiscardRecoveryMode::Create);

        let direct = [
            "--repo",
            "/code/x",
            "--discard",
            "literal[1].txt",
            "--confirm-discard",
            "discard-v1:def",
            "--discard-without-recovery",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let Command::Discard { confirmation, .. } = parse(&direct).unwrap().command else {
            panic!("expected a direct discard command");
        };
        let confirmation = confirmation.expect("direct discard must be confirmed");
        assert_eq!(confirmation.token, "discard-v1:def");
        assert_eq!(confirmation.recovery_mode, DiscardRecoveryMode::Omit);

        let undo = [
            "--repo",
            "/code/x",
            "--undo-discard",
            "abcd-1234",
            "--confirm-discard",
            "undo-v1:def",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let Command::UndoDiscard {
            recovery_id,
            confirmation_token,
        } = parse(&undo).unwrap().command
        else {
            panic!("expected an undo command");
        };
        assert_eq!(recovery_id, "abcd-1234");
        assert_eq!(confirmation_token.as_deref(), Some("undo-v1:def"));
    }

    #[test]
    fn discard_flags_never_fan_out_or_attach_to_another_command() {
        for invalid in [
            vec!["--discard", "a.txt"],
            vec![
                "--repo",
                "/code/a",
                "--repo",
                "/code/b",
                "--discard",
                "a.txt",
            ],
            vec![
                "--repo",
                "/code/a",
                "--discard",
                "a.txt",
                "--undo-discard",
                "abcd",
            ],
            vec!["--repo", "/code/a", "--push", "--confirm-discard", "token"],
            vec![
                "--repo",
                "/code/a",
                "--push",
                "--discard",
                "a.txt",
                "--confirm-discard",
                "token",
                "--discard-without-recovery",
            ],
            vec![
                "--repo",
                "/code/a",
                "--discard",
                "a.txt",
                "--confirm-discard",
                "token",
                "--discard-without-recovery",
                "--push",
            ],
            vec![
                "--repo",
                "/code/a",
                "--discard",
                "a.txt",
                "--discard-without-recovery",
            ],
            vec!["--repo", "/code/a", "--discard-without-recovery"],
            vec![
                "--repo",
                "/code/a",
                "--undo-discard",
                "abcd",
                "--confirm-discard",
                "undo-v1:abc",
                "--discard-without-recovery",
            ],
        ] {
            let argv = invalid.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse(&argv).is_err(), "accepted {argv:?}");
        }
    }

    #[test]
    fn discard_recovery_inventory_and_drop_have_independent_typed_commands() {
        let list = ["--repo", "/code/a", "--list-discard-recoveries"]
            .iter()
            .map(|argument| argument.to_string())
            .collect::<Vec<_>>();
        let listed = parse(&list).expect("a single-repository inventory query is valid");
        assert!(listed.json);
        assert!(matches!(listed.command, Command::ListDiscardRecoveries));

        let expected = "1111111111111111111111111111111111111111";
        let drop = [
            "--repo",
            "/code/a",
            "--drop-discard-recovery",
            "abcd-1234",
            "--expected-recovery-oid",
            expected,
        ]
        .iter()
        .map(|argument| argument.to_string())
        .collect::<Vec<_>>();
        let Command::DropDiscardRecovery {
            recovery_id,
            expected_recovery_oid,
        } = parse(&drop).unwrap().command
        else {
            panic!("expected a typed recovery drop");
        };
        assert_eq!(recovery_id, "abcd-1234");
        assert_eq!(expected_recovery_oid, expected);

        for invalid in [
            vec!["--list-discard-recoveries"],
            vec!["--repo", "/code/a", "--drop-discard-recovery", "abcd-1234"],
            vec![
                "--repo",
                "/code/a",
                "--list-discard-recoveries",
                "--expected-recovery-oid",
                expected,
            ],
            vec![
                "--repo",
                "/code/a",
                "--list-discard-recoveries",
                "--drop-discard-recovery",
                "abcd-1234",
                "--expected-recovery-oid",
                expected,
            ],
        ] {
            let invalid = invalid.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse(&invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn branch_publish_and_remote_delete_require_exact_oid_expectations() {
        let local = "1111111111111111111111111111111111111111";
        let remote = "2222222222222222222222222222222222222222";
        let publish_absent = [
            "--repo",
            "/code/a",
            "--publish-branch",
            "topic",
            "--expected-local-oid",
            local,
            "--expect-remote-absent",
        ]
        .iter()
        .map(|argument| argument.to_string())
        .collect::<Vec<_>>();
        let Command::PublishBranch {
            name,
            expected_local_oid,
            expected_remote,
            ..
        } = parse(&publish_absent).unwrap().command
        else {
            panic!("expected a typed branch publication");
        };
        assert_eq!(name, "topic");
        assert_eq!(expected_local_oid, local);
        assert_eq!(expected_remote, RemoteRefExpectation::Absent);

        let publish_retry = [
            "--repo",
            "/code/a",
            "--publish-branch",
            "topic",
            "--expected-local-oid",
            local,
            "--expected-remote-oid",
            local,
        ]
        .iter()
        .map(|argument| argument.to_string())
        .collect::<Vec<_>>();
        let Command::PublishBranch {
            expected_remote, ..
        } = parse(&publish_retry).unwrap().command
        else {
            panic!("expected a typed branch publication");
        };
        assert_eq!(
            expected_remote,
            RemoteRefExpectation::Exact(local.to_string())
        );

        let delete = [
            "--repo",
            "/code/a",
            "--delete-remote-branch",
            "origin/topic",
            "--expected-remote-oid",
            remote,
        ]
        .iter()
        .map(|argument| argument.to_string())
        .collect::<Vec<_>>();
        let Command::DeleteRemoteBranch {
            name,
            expected_remote_oid,
        } = parse(&delete).unwrap().command
        else {
            panic!("expected a typed remote branch deletion");
        };
        assert_eq!(name, "origin/topic");
        assert_eq!(expected_remote_oid, remote);

        for invalid in [
            vec!["--repo", "/code/a", "--publish-branch", "topic"],
            vec![
                "--repo",
                "/code/a",
                "--publish-branch",
                "topic",
                "--expected-local-oid",
                local,
                "--expected-remote-oid",
                remote,
                "--expect-remote-absent",
            ],
            vec![
                "--repo",
                "/code/a",
                "--delete-remote-branch",
                "origin/topic",
            ],
        ] {
            let invalid = invalid.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse(&invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn amend_rewrites_one_repository_at_a_time() {
        let argv = [
            "--repo", "/code/a", "--repo", "/code/b", "--commit", "both", "--amend",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let error = parse(&argv)
            .err()
            .expect("a tip rewrite across two repositories must be refused");
        assert!(error.contains("one repository at a time"), "{error}");

        // Plain --commit still fans out: that is what the --report-then-commit flow uses
        let plain = ["--repo", "/code/a", "--repo", "/code/b", "--commit", "both"]
            .iter()
            .map(|arg| arg.to_string())
            .collect::<Vec<_>>();
        assert!(parse(&plain).is_ok());
    }

    #[test]
    fn commit_shaping_flags_are_refused_outside_a_commit() {
        for argv in [vec!["--signoff"], vec!["--push", "--amend"]] {
            let argv: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
            let error = parse(&argv)
                .err()
                .expect("a commit-shaping flag without a commit must be refused");
            assert!(error.contains("--amend and --signoff"), "{error}");
        }
    }

    #[test]
    fn history_identity_guards_survive_argument_parsing() {
        let argv = [
            "--repo",
            "/code/x",
            "--merge",
            "origin/main",
            "--expected-branch",
            "main",
            "--expected-upstream",
            "refs/remotes/origin/main",
            "--expected-head",
            "1111111111111111111111111111111111111111",
            "--expected-target",
            "2222222222222222222222222222222222222222",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect::<Vec<_>>();
        let opts = parse(&argv).expect("the guarded history command is valid");
        let Command::History { options, .. } = &opts.command else {
            panic!("expected a typed history command");
        };
        assert_eq!(options.expected_branch.as_deref(), Some("main"));
        assert_eq!(
            options.expected_upstream.as_deref(),
            Some("refs/remotes/origin/main")
        );
        assert_eq!(
            options.expected_head.as_deref(),
            Some("1111111111111111111111111111111111111111")
        );
        assert_eq!(
            options.expected_target.as_deref(),
            Some("2222222222222222222222222222222222222222")
        );
    }

    #[test]
    fn the_checkout_guards_go_with_every_operation_that_moves_the_branch() {
        let oid = "1111111111111111111111111111111111111111";
        for (operation, branch, upstream) in [
            ("--merge", true, true),
            ("--rebase", true, true),
            ("--reset", true, false),
            ("--cherry-pick", true, false),
            ("--revert", true, false),
            ("--delete-tag", false, false),
            ("--checkout-commit", false, false),
        ] {
            for (guard, value, allowed) in [
                ("--expected-branch", "main", branch),
                ("--expected-head", oid, branch),
                ("--expected-upstream", "refs/remotes/origin/main", upstream),
                ("--expected-target", oid, upstream),
            ] {
                let words = argv(&["--repo", "/code/x", operation, "name", guard, value]);
                assert_eq!(parse(&words).is_ok(), allowed, "{operation} {guard}");
            }
        }
    }

    #[test]
    fn a_remote_plan_guard_keeps_each_exact_identity_with_its_repository() {
        let argv = [
            "--push",
            "--repo",
            "/tmp/repo",
            "--expected-state",
            "/tmp/repo",
            "main",
            "refs/remotes/team/origin/main",
            "team/origin",
            "refs/heads/main",
            "1111111111111111111111111111111111111111",
            "2222222222222222222222222222222222222222",
        ]
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>();

        let opts = parse(&argv).expect("the complete guard is valid");
        let Command::Push(plan) = &opts.command else {
            panic!("expected a typed push command");
        };
        let guard = &plan[0];
        assert_eq!(guard.path, "/tmp/repo");
        assert_eq!(guard.branch, "main");
        assert_eq!(guard.upstream, "refs/remotes/team/origin/main");
        assert_eq!(guard.remote, "team/origin");
        assert_eq!(guard.remote_ref, "refs/heads/main");
        assert_eq!(guard.head, "1111111111111111111111111111111111111111");
        assert_eq!(guard.target, "2222222222222222222222222222222222222222");
    }

    #[test]
    fn parsing_does_not_resolve_or_match_expected_state_paths() {
        let argv = [
            "--push",
            "--repo",
            "/not/a/repository",
            "--expected-state",
            "/a/different/spelling",
            "main",
            "refs/remotes/origin/main",
            "origin",
            "refs/heads/main",
            "1111111111111111111111111111111111111111",
            "2222222222222222222222222222222222222222",
        ]
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>();

        let opts = parse(&argv).expect("path identity belongs to app target binding");

        let Command::Push(plan) = &opts.command else {
            panic!("expected a typed push command");
        };
        assert_eq!(plan[0].path, "/a/different/spelling");
    }

    fn argv(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn push_read_only_overrides_one_named_repository_and_no_more() {
        for ok in [
            argv(&["--repo", "/code/a", "--push", "--push-read-only"]),
            argv(&["--push-read-only", "--sync", "--repo", "/code/a"]),
        ] {
            assert!(parse(&ok).is_ok(), "refused {ok:?}");
        }
        for tree in [
            argv(&["--push", "--push-read-only", "-y"]),
            argv(&["--sync", "--push-read-only", "-y"]),
            argv(&[
                "--repo",
                "/code/a",
                "--repo",
                "/code/b",
                "--push",
                "--push-read-only",
            ]),
        ] {
            let error = parse(&tree).err().unwrap_or_default();
            assert!(
                error.contains("exactly one --repo"),
                "{tree:?} would push every read-only clone it names: {error:?}"
            );
        }
        for other in [
            argv(&["--repo", "/code/a", "--push-read-only"]),
            argv(&["--repo", "/code/a", "--push", "--push-read-only", "--pull"]),
            argv(&["--repo", "/code/a", "--fetch-only", "--push-read-only"]),
        ] {
            let error = parse(&other).err().unwrap_or_default();
            assert!(
                error.contains("only applies to --push or --sync"),
                "{other:?}: {error:?}"
            );
        }
    }

    #[test]
    fn expected_stashes_pins_a_clear_and_nothing_else() {
        let top = "a".repeat(40);
        let next = "B".repeat(40);
        let list = format!("{top},{next}");
        let Command::Stash { options } = parse(&argv(&[
            "--repo",
            "/code/a",
            "--stash",
            "clear",
            "--expected-stashes",
            &list,
        ]))
        .unwrap()
        .command
        else {
            panic!("expected a stash command");
        };
        assert_eq!(
            options.expected,
            Some(vec![top.clone(), next.to_lowercase()])
        );

        let Command::Stash { options } = parse(&argv(&[
            "--repo",
            "/code/a",
            "--stash",
            "clear",
            "--expected-stashes",
            "",
        ]))
        .unwrap()
        .command
        else {
            panic!("expected a stash command");
        };
        assert_eq!(
            options.expected,
            Some(Vec::new()),
            "an empty list is an empty stack"
        );

        let Command::Stash { options } = parse(&argv(&["--repo", "/code/a", "--stash", "clear"]))
            .unwrap()
            .command
        else {
            panic!("expected a stash command");
        };
        assert_eq!(
            options.expected, None,
            "without the flag, clear is unchanged"
        );

        for elsewhere in [
            argv(&[
                "--repo",
                "/code/a",
                "--stash",
                "drop",
                "--stash-index",
                "0",
                "--expected-stashes",
                &top,
            ]),
            argv(&["--repo", "/code/a", "--push", "--expected-stashes", &top]),
        ] {
            let error = parse(&elsewhere).err().unwrap_or_default();
            assert!(
                error.contains("only applies to --stash clear"),
                "{elsewhere:?}: {error:?}"
            );
        }
        for malformed in ["abc123", &format!("{top},"), &"g".repeat(40)] {
            let bad = argv(&[
                "--repo",
                "/code/a",
                "--stash",
                "clear",
                "--expected-stashes",
                malformed,
            ]);
            assert!(parse(&bad).is_err(), "accepted {malformed:?}");
        }
    }
}
