//! The body of `--help`.
//!
//! It gets a file of its own because it is **documentation to be read by people and
//! agents**, not code — mixed in with the parsing logic, each would drown the other.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const HELP: &str = r#"gitdash — recursively scan and manage git repositories in bulk

  Scans every git repository under a root directory, lists them, and acts only once
  you confirm. It is both the engine behind GitDash.app and a CLI you can use on its
  own or call from scripts and agents.

Safety floor (every sub-operation honours it)
  · Fast-forward only; never produces a merge commit
  · Repositories with uncommitted changes are only fetched, never touched in the
    working tree by default; --pull-dirty asks Git to try safely, and --auto-stash
    explicitly moves tracked work aside and restores it
  · push never adds --force; deleting a branch always uses git branch -d, never -D
  · Repositories that have diverged from the remote are reported, not resolved

Usage
  gitdash [options]

Scan scope
  -r, --root <dir>       Root directory to scan (default ~/Code, or $GITDASH_ROOT)
      --scan-report      With --json, include zero-based unavailable root positions
                         alongside the repositories in a scan report
  -d, --max-depth <N>    How many levels down to look for .git (default 6)
  -t, --timeout <secs>   Network timeout per repository (default 120)
  -j, --jobs <N>         Local scan concurrency (default = CPU core count)
      --net-jobs <N>     Network operation concurrency (default 8)
      --repo <path>      Act on this repository only; repeatable. Given it, the whole
                         tree is not scanned

Bulk operations (with no action flag, enters interactive mode)
      --pull             Fast-forward the selected repositories. The default action, and
                         worth spelling out: a command line that names no verb enters
                         interactive mode, which a script or an agent must not do
      --push             Push the commits the local side is ahead by
      --sync             Pull what needs pulling, push what needs pushing
      --fetch-only       Fetch from the remote only; leave the working tree alone
      --fetch-all-remotes
                         Fetch from every configured remote of one --repo, one pinned
                         fetch each — never `fetch --all`, whose destinations come from
                         repository config rather than from here
      --clone <url>      Clone one repository into the first --root. --clone-into <name>
                         picks the directory; without it, the name the URL ends with.
                         An existing destination is left alone, never overwritten
      --checkout <branch>
                         Switch branches; requires --repo. When the branch exists only
                         on the remote, a local branch tracking it is created
      --auto-stash       Stash before pulling, apply that exact entry with --index,
                         then remove it atomically when it is the sole stash entry
                         (otherwise keep the backup; off by default)
      --pull-dirty       Try a ff with a dirty working tree in place (git preserves
                         paths the update does not replace and stops before overwriting
                         one it would); cannot be combined with --auto-stash
      --expected-state <path> <branch> <local-upstream-ref> <remote> <remote-ref>
                       <head-oid> <target-oid>
                         Repeatable exact guard for a read-first pull/push/sync plan;
                         each guard must match one --repo; stop if it changes
      --fetch-before-pull
                         Check --expected-state before fetching for a direct pull
                         and allow the fetch to advance the upstream tip

Directory ownership (a folder from another machine is not yours as far as git is concerned)
  Git refuses to touch a repository owned by another user, so a checkout copied off another
  computer, restored from a backup, or reached across a mount reads as "dubious ownership"
  and nothing inside it can be seen — not its branch, not its remote, not its changes. A
  scan lists such a repository as unreadable, carrying git's own reason, rather than leaving
  it out. The exception is a safe.directory entry in your global git config.
      --trust            Add exactly one --repo to safe.directory, using the path git
                         itself named in the refusal, then check that git will now open
                         it. -n prints the line without writing it. It grants git trust
                         in a directory belonging to another account, so it takes one
                         repository at a time and never a pattern; the receipt carries
                         the command that undoes it

Authentication (gitdash keeps its own credentials, not the operating system's)
  Every git process gitdash starts has the inherited credential helper chain switched off
  and this binary put in its place, so Git Credential Manager and gh are not consulted and
  a token stored here is the only one that answers. Nothing in your git config is changed:
  the helper is injected per process, and a terminal in the same repository is unaffected.
  Credentials are held per account per host — one sign-in covers every repository under
  that owner — and are encrypted at rest by the platform (DPAPI on Windows, the login
  keychain on macOS). GITDASH_CREDENTIAL_STORE overrides where the store lives.
      --credential get   Answer one git credential request on stdin/stdout. Git invokes
                         this itself; it is not normally run by hand
      --credential save  Save the credential given on stdin, in git's own key=value
                         grammar: protocol, host, path, username, password. This is
                         what signing in does
      --credential store Git calls this after every request a credential authenticated.
                         Nothing is written: the credential it carries is the one that
                         request began with, which may be older than the one saved since
      --credential erase Git calls this after a refused request. The token is kept and the
                         refusal is written to the run log: one refusal does not prove a
                         token stopped working, and signing in again replaces it
      --credential forget
                         Remove the credential for the scope given on stdin (protocol,
                         host, path). This is what signing out does
      --credential list  Print one line per stored account: scope, then username. No
                         secret is ever printed

Push access (a clone of somebody else's repository is not yours to push to)
  Nothing local tells your own repository apart from a clone of someone else's — same
  branch, same upstream, the same commits waiting. Only the remote knows, so gitdash
  asks it and writes the answer into that clone's .git/config for that remote, as
  remote.<name>.gitdash-pushaccess. A repository whose current branch tracks a remote
  recorded readonly is left out of every batch push and of the push half of sync, and
  stays in the listing pulling normally.
      --push-access <auto|readonly|writable>
                         Record it by hand, with --repo, for the remote the current
                         branch tracks. auto clears the record and lets the next fetch
                         settle it again
      --push-read-only   Push a repository recorded readonly anyway. This is what the
                         app sends when you press Push on one repository's own row.
                         With --push or --sync and exactly one --repo
      --no-push-access-probe
                         While fetching, do not ask whether a push would be accepted.
                         That question is settled with `git push --dry-run` — git's own
                         "do everything except send the updates", so no commit of yours
                         leaves — and only for a repository that has commits waiting
                         and no answer on record, which makes it a one-off per remote

Committing and staging
      --commit <message> Commit, together with --repo. By default only what is
                         **already staged** gets committed
      --amend            Replace the branch tip instead of adding a commit. With
                         --commit the message is replaced; alone, it is kept. The
                         old commit stays reachable in the reflog. Pass
                         --expected-head <oid>, --expected-branch <name> and
                         --expected-index <indexIdentity> guard reviewed amendments
      --signoff          Append a Signed-off-by trailer (git commit -s)
      --stage-all        git add -A first
      --stage-all-if-empty
                         Keep staged changes; only if there are none, git add -A first
      --stage <path>     git add this path; repeatable
      --unstage <path>   Withdraw from the index (working tree untouched); repeatable.
                         Refused for a file git still reports as conflicted
      --unstage-conflicted
                         Allow that refused unstage. It drops git's record of the
                         conflict, and a stopped merge or rebase can then be finished
                         with HEAD's side of the file while your markers remain
  Without --commit, --stage / --unstage only touch the index

Working-tree discard (exactly one --repo)
      --discard <path>   Plan a working-tree-only discard of one literal file; repeatable.
                         The index is preserved, including the staged half of MM files.
                         Directories, conflicts and nested repositories are refused
      --confirm-discard <confirmation-token>
                         Apply the matching fresh plan. By default, GitDash writes a private
                         refs/gitdash/discard recovery before changing any file (never refs/stash)
      --discard-without-recovery
                         With --discard and --confirm-discard, apply without a private recovery.
                         GitDash Undo is unavailable, and an earlier path remains discarded if a
                         later path fails. This flag is refused for an unconfirmed plan
      --undo-discard <recovery-id>
                         Plan an undo. Repeat with --confirm-discard <confirmation-token>;
                         refused if the
                         discarded paths no longer have the post-discard state
      --list-discard-recoveries
                         Print this linked worktree's durable recovery inventory as JSON
      --drop-discard-recovery <recovery-id>
                         Forget one recovery ref only while it still equals
                         --expected-recovery-oid <oid>. Dry-run returns a Ready receipt
  -n / --dry-run always prints the current plan and never applies, undoes, or drops it

Viewing
      --probe            Re-read state and print Repo[] JSON, changing nothing. Use it
                         with --repo; without --repo it equals a full --json scan
      --ignore-paths     Print IgnoreList[] JSON: what each repository's own ignore
                         rules exclude. This is what the GUI's file watcher respects,
                         rather than guessing which directory names are build output
      --remote-check     Ask the remotes whether they hold anything you do not, and
                         print RemoteCheck[] JSON. One ls-remote per repository: it
                         reaches the network but downloads nothing and writes nothing,
                         so unlike --fetch-only it is safe to point anywhere. Answers
                         yes or no, not how many commits — only a fetch knows that
      --path <pattern>   Print matching repository paths, closest first, one per line.
                         Supports * and ? (no regex); with --repo it ranks those alone.
                         For use from a shell:
                           gd() { local d; d=$(gitdash --path "$1"|head -1) && cd "$d"; }
      --detail <path>    Single-repository detail JSON (commit graph + changed files)
      --graph-limit <N>  How many commits --detail's graph carries (default 100).
                         0 means every commit in the repository
      --diff <path>      Single-repository diff JSON
      --diff-staged      Look at staged changes (default is the unstaged working tree)
      --diff-file <file> Look at this file only; repeatable
      --diff-context <N> Lines of diff context (default 3)
      --diff-rev <sha>   Diff that revision against its first parent instead of the
                         working tree — how a stash entry's contents are read
      --diff-max-bytes <N> Cap on one file's diff body (default 200000; beyond it the
                         body is cut off and marked truncated)
      --show <path>      One commit in full — metadata, message and per-file churn —
                         together with --show-sha <sha>

Stash
      --stash <action>   list | push | apply | pop | drop | clear, together with --repo.
                         clear drops every entry at once; its dry run and result name
                         the exact count
      --stash-index <N>  Which entry (default 0 = top of stack; drop must be explicit)
      --stash-sha <sha>  Pin an entry by the sha from --stash list; indices drift once
                         the stack changes, a sha does not. Worth always passing to drop
      --expected-stashes <sha,sha,...>
                         With --stash clear: the full shas from --stash list, top first.
                         If the stack differs when clear runs, nothing is dropped
      --stash-message <text>
      --include-untracked  Include New files in --stash push
      --stash-staged     Stash only what the index holds (git stash push --staged);
                         cannot be combined with --include-untracked

History (exactly one --repo; explicit, and confirmed in the GUI before the engine runs)
      --create-branch <name>  Create a branch (--at <sha> to place it; default HEAD;
                         --checkout-new also switches to it)
      --delete-branch <name>  Delete a local branch with -d — refused when unmerged.
                         --force-delete uses -D and loses those commits; be sure
      --rename-branch <old> --to <new>
                         Rename a local branch with -m — refused if <new> exists.
                         A remote branch, if any, keeps its old name
      --publish-branch <name>
                         Push a local branch to a remote for the first time and set
                         its upstream (git push -u). With several remotes, name one
                         with --to-remote <remote>. Requires --expected-local-oid <oid>
                         and exactly one of --expected-remote-oid <oid> or
                         --expect-remote-absent; refused when already tracking
      --publish-project <branch>
                         Publish the checked-out branch of one committed repository to
                         an empty --remote-url <url>, guarded by --expected-head <oid>.
                         Uses --to-remote <name> (default origin), refuses credentials
                         in the URL and any unrelated remote ref, and cannot replace a
                         different remote commit
      --delete-remote-branch <remote/branch>
                         Delete a branch from its remote (git push --delete), in the
                         tracking spelling shown by the interface. Local branches are
                         untouched. Requires --expected-remote-oid <oid>; the remote may
                         still refuse (protected branch)
      --tag <name>       Tag a commit (--at <sha>; default HEAD). --tag-message <text>
                         makes it an annotated tag object
      --delete-tag <name>  Delete a local tag; a pushed tag stays on the remote
      --checkout-commit <sha>
                         Check out one commit with a detached HEAD — no branch moves,
                         and git still refuses to overwrite uncommitted work
      --archive <ref> -o <path>
                         Write the tracked files at a commit into an archive; the
                         extension picks the format (.zip, .tar, .tar.gz)
      --resume <step>    continue | skip | abort the merge, rebase, cherry-pick or
                         revert that is stopped part-way through. Which one it is
                         comes from git's own markers, read immediately before acting;
                         --expected-operation <name> stops if that is no longer it
      --cherry-pick <sha>  Apply one commit onto the current branch
      --revert <sha>     Add a new commit that undoes an old one
      --merge <ref>      Merge a branch or commit into the current branch. A conflict
                         stops with the state left for you and the way out in the message
      --rebase <ref>     Rebase the current branch onto a ref
      --expected-branch <name>
      --expected-upstream <full-ref>
      --expected-head <oid>
      --expected-target <oid>
                         Optional identity guards for a multi-step merge/rebase; stop if
                         the checkout or either confirmed commit changed. The branch and
                         head guards also go with --reset, --cherry-pick and --revert
      --reset <sha>      Move the current branch to a commit; --reset-mode soft|mixed|hard
                         (default mixed). hard discards uncommitted changes; the previous
                         position is kept as ORIG_HEAD. --expected-head <oid> stops it if
                         the branch has moved since that commit was seen

Work trees (exactly one --repo for the three that act)
      --worktrees <path> List every work tree of this repository, wherever on disk it
                         sits — a scan only sees the ones under a --root, git sees all
      --worktree-add <path>  Add one. --worktree-branch <name> is the branch it checks
                         out: an existing one, local or remote-only, or a new one if no
                         branch has that name. --worktree-from <ref> says where a new
                         branch starts (default HEAD) and cannot be given for one that
                         already exists. git refuses a branch another work tree holds
      --worktree-remove <path>  Remove one. git refuses while it holds uncommitted work
                         or is locked; --worktree-force overrides that and loses the work
      --worktree-prune   List registrations of work trees whose directory is gone
      --worktree-prune-apply  Actually clear them

Repository manifest (moving machines / rebuilding after a loss)
      --export           Write a manifest: rel<TAB>url<TAB>branch, plus a #worktree line
                         per linked work tree. Use with -o to write a file, and with
                         --repo to export only those repositories; without --repo it
                         exports the whole tree. Repositories with no remote, anything
                         no --root covers, and anything belonging to a root other than
                         the first are left out — the manifest says where to put a clone
                         relative to one root, and those have no such place. A work tree
                         whose own repository is not in the manifest goes the same way
      --restore <file>   Clone back the repositories the manifest lists but that are
                         **missing**. Anything already present is left exactly as it is
                         and never overwritten. Use with -n to see what it would do

Branch cleanup
      --prune-branches   List local branches safe to delete (reports only, deletes none)
      --prune-apply      Actually perform the deletion
      --no-remote-prune  Skip the "clear tracking branches deleted on the remote" step
      --with-cleanup     While scanning, also count each repository's cleanable branches
                         (somewhat slower)

Arbitrary git commands (**not one** of the safety rules applies here)
      --exec <git args…>  Run `git <args…>` inside every target repository. Every
                         argument after it belongs to it, so it must come last. The
                         command is always git, never a shell. -y is mandatory; pair it
                         with -n to see which repositories it would run on first
                           gitdash -y --exec fetch --all --prune
                           gitdash --repo ~/Code/foo -y --exec log -1 --oneline

Reports for agents
      --report           Print a plain-text report: paths, state, change lists, and a
                         sample of this repository's commit message style. By default
                         only repositories with changes are listed
      --report-all       List repositories without changes too
      --report-diff      Include the diff body in the report
  -o, --out <file>       Write to a file instead of stdout

Other
      --json             Emit JSON (this is what GitDash.app uses)
  -n, --dry-run          List only; change nothing
  -y, --yes              Skip confirmation and run everything
      --trace-git        Write every git invocation to stderr as it finishes:
                         [git] <ms>ms <exit> <dir> -- git <args>. A diagnostic; it
                         changes nothing about what runs
  -q, --quiet            Write to the log only, not the screen (needs -y)
      --notify           Post a system notification on failure (macOS only)
      --log-dir          Print the directory the run log is written to, and exit. The log
                         records every operation with its result and what git said
  -h, --help             This help
  -V, --version          Version number

At the confirmation prompt in interactive mode you can type
  Enter / y     Update every updatable repository in the listing
  1,3 5-7       Update these numbers only (commas, spaces and ranges all work)
  dirty         Update only those with uncommitted changes
  behind        Update only those behind the remote
  ahead         Update only those with local commits waiting to push
  n / q         Do nothing and quit

Exit codes
  0  all good     1  an operation failed     2  bad arguments

Examples
  gitdash -r ~/Code                          Scan, then pick what to update interactively
  gitdash -r ~/Code -n                       Just show the listing
  gitdash --report -o /tmp/repos.txt         Export a report for an agent to write from
  gitdash --repo ~/Code/foo --stage-all --commit "fix: drop duplicate repos while scanning"
  gitdash --prune-branches                   See how many branches each repository can shed
  gitdash --prune-apply -y                   Actually clean up
"#;

#[cfg(test)]
mod tests {
    use super::HELP;

    #[test]
    fn help_names_new_files_without_exposing_gits_internal_status_term() {
        assert!(HELP.contains("--include-untracked  Include New files"));
        assert!(!HELP.contains("Include untracked files"));
    }
}
