# GitDash guide

[Download GitDash](../README.md#download) · [Keyboard shortcuts](#keyboard-shortcuts) · [CLI reference](#command-line-guide) · [Known limitations](#known-limitations)

## What GitDash does

### Find, organize, and select repositories

GitDash discovers repositories under multiple folders, including nested or overlapping roots, and deduplicates them by their resolved Git top level. Discovery is cached: adding a folder and pressing Rescan walk the directory tree; ordinary refreshes and reopening the hidden window only re-read known repositories. The default CLI root is `~/Code`, the default depth is six, and both are configurable.

A scan accounts for everything it could not read. A repository Git refuses to open stays in the list as an unavailable row carrying Git's own reason instead of dropping out of it; the usual cause is a checkout copied from another machine, which Git rejects for dubious ownership until its folder is named in `safe.directory`. Such a row offers **Trust folder**, which reads the exact `git config` line first, shows it, and records it only after you agree. A folder the scan cannot list has no repository to show, so it is named on the scan report beside the depth-limit count.

The desktop list can be:

- searched by path, branch, or remote;
- filtered by one or more repository statuses;
- shown in the default List layout or the Cards layout;
- grouped by remote account or top-level directory;
- sorted by name or recent commit;
- pinned, hidden, or collected into named workspaces; and
- selected individually, by group, or across the current visible scope.

The number beside Repositories counts the current workspace after search and hidden settings. Click a status to show its matches. Ctrl-click (also ⌘-click on Mac) adds or removes a status. A repository matching any selected status appears once. Click the only selected status again or use × to clear status filters without clearing search. Each count stays independent of other status selections.

Pull, Push, Edits and Issues stay visible even at zero. Pull and Push count current branches behind and ahead of their upstream, respectively. A diverged branch counts in both, and a read-only remote can still have local commits ahead. The batch buttons below retain their own eligibility checks. Edits covers staged, unstaged and untracked files. Issues includes unavailable repositories, divergence, read-only branches with commits ahead, and operations that warned or failed. The right-hand menu offers Other branches, Stashes and Diverged. In narrow windows the View menu groups the display controls.

The List/Cards choice is saved locally and is independent of Account/Folder grouping. In the List layout the settings menu also chooses two-line rows (the default) or one-line rows, and that choice is saved locally too. Both layouts show the same repository state and actions; switching layouts does not change grouping, sorting, filters, workspace scope, or selection.

Use the pin on a List row or Card to move it into the first group, sorted by name or recent commit. The pin button beside Pull counts pinned repositories in the current workspace, search and hidden scope. It starts on and keeps those repositories visible across status filters. Turn it off to apply the same filters to pinned repositories. GitDash saves both the pins and the switch locally. Clearing status filters leaves the switch alone.

A pinned repository outside the selected statuses stays available for individual actions. Its batch checkbox is disabled while it falls outside the filter. It contributes nothing to batch totals or targets, and its saved checkbox choice returns when it matches again.

Account grouping sees through SSH host aliases. When a remote says `git@github-secondary:owner/repo.git` and `~/.ssh/config` maps `github-secondary` onto `github.com`, the row is grouped and labeled under `github.com/owner` — one account, one group, however many aliases reach it — and searching the alias still finds the row. The account badge's tooltip names the alias, because the alias is which key the repository authenticates with. The clone URL is reported and exported exactly as configured, so manifests and restores keep working through the alias.

The selected count always describes what is visible after workspace, search, filter, and hidden-state rules. Operation counts narrow that selection again to repositories eligible for the requested action, and the batch toolbar's Push, Sync and Pull show how many selected repositories each would act on. This prevents a button showing two visible targets from silently acting on seven hidden ones.

Each List row or Card shows repository identity, branch, local path, remote relationship, latest commit age, stashes, and working-tree totals. `↑2` means two local commits are waiting to push; `↓3` means three remote commits are waiting to pull. `N2 A1 M5 R4 D1` partitions unique changed files into New, added-to-the-index, modified, renamed, and deleted paths, and a category with no files is not drawn; one path is counted once even when it has both staged and unstaged changes. Hover that file-count summary to inspect a bounded Changes list, then open Details to browse every reported path. Git tracks files rather than folders, so directory changes are represented by their changed files rather than a separate folder count. An unstaged move is still an old-path deletion plus a New path; Git can identify its rename after it enters the index. `+12 −3` shows text-line churn across staged, unstaged, and New text; hover that line-count summary for a bounded content-diff preview, then open Details for the larger per-file view. New text uses an empty baseline, so every line is an addition; binary files contribute zero text lines. Status, line counts, and content diffs share GitDash's finite 1,000-file inexact-rename limit. If Git must skip that bounded phase, the item warns that its A/D partition may contain unresolved moves and withholds inflated line totals. The path remains visible because two checkouts can share the same remote name. A row models the checked-out branch; a compact count on it gives the number of other local branches holding work their remote lacks, and hovering or pressing it lists every one of them in full. Linked work trees and stashes are counted the same way: each is an icon with a number, and its card lists the branch every work tree has checked out or every stash entry. The badge appears on one row per repository family, and the Other branches filter lists those repositories. Push and batch Push still send only the checked-out branch. A transfer button with nothing known to do is drawn quiet, returns to full contrast on hover or focus, and stays pressable.

### Authentication

GitDash keeps its own credentials rather than using the ones your terminal uses. Every Git
process it starts has the inherited credential-helper chain switched off — Git Credential
Manager, `gh` and anything else in your Git configuration are not consulted — and GitDash
answers those lookups from its own store instead.

Nothing in your Git configuration is changed. The redirection is injected per process, so a
terminal in the same repository keeps using whatever it used before. The trade is the obvious
one: a private repository fails until you sign that account in to GitDash, and supplying the
credential in a terminal will not help.

- **One credential per account per host.** Signing in to `github.com/yourname` once covers
  every repository under that owner. The account heading in the repository list offers it and
  shows which accounts are still signed out; when an operation over an HTTPS remote fails to
  authenticate, its receipt offers the same sign-in.
- **Two ways in.** *Sign in with GitHub* uses OAuth device flow: you read a short code and
  enter it on GitHub's own page, so no secret is ever typed into GitDash. Pasting an access
  token works for any host, and the dialog can open GitHub's token page with the right scope
  already chosen. Either way the token is checked against the host first, and filed under
  whichever account the host says it belongs to.
- **Browser sign-in needs a client ID, which is a setting rather than a build flag.** GitHub
  has no dynamic client registration, so device flow requires an OAuth application registered
  once. Register one with *Enable Device Flow* ticked and paste its Client ID into the sign-in
  dialog; it is saved as ordinary configuration and takes effect immediately — GitDash does
  not need rebuilding, and a client ID is public, so it is not kept in the credential store.
  Packaged builds may bake in a default with `GITDASH_GITHUB_CLIENT_ID`; the saved value wins.
- **Encrypted at rest by the platform** — DPAPI on Windows, the login keychain on macOS.
  Elsewhere the store is an owner-only file, which is stated plainly rather than dressed up.
- **A saved token stays until you replace it.** Git tells its credential helper whenever a
  server refuses a request, and GitDash writes that refusal to the run log but keeps the
  token: a network or server hiccup sends the same signal as a revoked token, and deleting on
  it threw away tokens that still worked. A token that really was revoked keeps failing with
  an authentication receipt, whose Sign in replaces it; Sign out removes one on purpose.

The CLI shares the store: `gitdash --credential list` prints the accounts in it and
`gitdash --credential forget` removes one. `gitdash --credential save` is what signing in runs; a failed `save` or `forget` exits non-zero. No command ever prints a secret. Because the CLI can
change the store, an operation that fails to authenticate makes the window re-read its
signed-in accounts.

### Remote operations and safety

GitDash models synchronization by commit topology, not by whether changed files overlap:

| State | Pull | Push | Sync |
|---|---|---|---|
| Equal | Nothing to do | Nothing to do | Nothing to do |
| Behind only: `ahead=0`, `behind>0` | Fast-forward | Not needed | Fast-forward |
| Ahead only: `ahead>0`, `behind=0` | Not needed | Ordinary non-force push | Push |
| Diverged: both positive | Cannot fast-forward | Non-fast-forward; no force | Stop for Merge or Rebase |

The main operations are:

- **Fetch** downloads objects and refreshes remote-tracking refs without moving a local branch, index entry, or working-tree file.
- **Pull** fetches, then fast-forwards only. A dirty repository is protected in a batch; a single-repository pull lets Git keep non-overlapping local work and refuses before overwriting a path.
- **Push** fetches and probes first, freezes the exact branch, remote, ref, and commit identities shown in its confirmation, then pushes only that branch. GitDash never adds `--force`.
- **Sync** fetches once, fast-forwards behind-only repositories, pushes ahead-only repositories, and reports divergence.
- **Resolve history** is the explicit single-repository exit from divergence. It shows both commit counts and identities, then offers Merge or Rebase, optionally followed by a guarded Push. The confirmation explains that Merge joins histories while Rebase rewrites local commit IDs.

Batch operations never choose Merge or Rebase. Their safety floor is fast-forward-only, no force-push, and no automatic action on divergence. A repository with uncommitted changes is fetched and left alone by default. Auto stash is optional and applies only to user-started work; unattended auto-pull never inherits it.

When Auto stash is enabled, GitDash stores tracked changes in a uniquely labelled stash, fast-forwards the pinned target, and restores that exact stash with staged state. It drops its backup only after verifying a complete restore and a safe atomic cleanup. A restore conflict leaves the files for inspection and keeps the stash. New and ignored files are never stashed or overwritten. When the only uncommitted tracked changes are inside a submodule, `git stash` cannot set them aside, so GitDash stashes nothing, pulls nothing, and says so.

Push access is remembered per remote, as `remote.<name>.gitdash-pushaccess` in the clone's `.git/config`, and a repository row reports the verdict of the remote its checked-out branch tracks. A per-clone `gitdash.pushaccess` value is honoured only in a repository with exactly one remote, is never written, and is removed the next time a per-remote value is written. A repository whose tracked remote is recorded read-only still fetches and pulls but is excluded from batch pushes. GitDash learns access from a real refusal, a one-time `git push --dry-run` probe during Fetch, or a manual setting from the row menu, which names the remote it records and is unavailable, with the reason, when the checked-out branch tracks no remote branch. Authentication failures are not mistaken for permanent read-only access.

Remote plans are read-first and confirmation-bound. Immediately before a write, the engine rechecks repository top level, branch, upstream, remote/ref identity, and expected commits. A changed target stops that repository and asks for a new plan instead of redirecting the operation. A confirmed Push or Sync plan is not fetched again: the app passes the exact state the plan pinned, so the engine fast-forwards to exactly the planned commit or pushes exactly the planned head. If the remote moved after the plan was made, Git refuses the push, GitDash reports that the remote changed after the plan was made, pushes nothing, asks for a new plan, and does not record the remote read-only. Git itself remains the final authority for server-side acceptance and worktree collision checks.

A Push or Sync plan lists only repositories that will be written, are blocked, or failed planning; already-up-to-date repositories stay in the safety classification but do not become rows of noise. If every target is already up to date, GitDash shows one compact result and closes it after three seconds; interacting with the result keeps it open. After a Push or Sync press GitDash still fetches and builds the plan. When the plan is routine — every listed repository is either being written to or already up to date, nothing is blocked, a Sync would not auto-stash, and it is not the read-only override — and the fetch found every target exactly as the press saw it (same branch, upstream, commits, ahead/behind and push access; for Sync also whether the working tree is dirty), the plan is applied at once with no dialog and each row's receipt reports the outcome. A routine plan that differs from what was pressed shows its confirmation, which counts down for three seconds and then applies itself, showing the seconds on the button it is about to press. Pressing that button applies the plan immediately; any key, a click elsewhere, scrolling, the window losing focus, or the window being hidden holds the countdown indefinitely. Cancel and Escape close it as always. A plan holding anything blocked, and a Sync that would auto-stash somebody's uncommitted work, always waits for a press. So does the read-only override, which is the one Push that is a deliberate exception to the batch floor. A plan that arrives while a scan or another operation is running is shown rather than applied, and a plan whose request went stale because another dialog or Details was opened while it was being built is dropped. Push and Sync started from the Details footer follow the same rules.

### Details, changes, and history

Details opens one repository without rescanning the tree:

- **Changes** presents conflicted, staged, unstaged, and New files as a compact tree, with per-file status, diff scrolling, and a commit box. New text is shown by default as a bounded empty-baseline patch, with every line marked as an addition; it never has to enter the index just to be inspected. A working-tree file's context menu can edit it in GitDash, open it in the external editor, stage it, or plan a discard. A working-tree directory can be opened externally, staged, or discarded as a tree; tree actions freeze the explicit changed-file list shown under that directory, so a file that appears later is not swept into the operation. Staged files and directories can be opened or unstaged, but never discarded from that section. A reviewed discard changes only the working-tree side and preserves the index, including the staged half of a partly staged file. Its confirmation offers **Discard without recovery** and **Create recovery and discard** as separate explicit actions. The recoverable choice writes private recovery data before applying and can be undone; the direct choice creates no GitDash recovery and cannot be undone by GitDash. Durable recoveries remain listed for their linked worktree; an unsealed recovery stays visible for inspection but cannot be undone automatically, and **Forget** removes only the exact reviewed private recovery ref without changing the worktree or index. Conflicted or unsafe repository boundaries stop instead of guessing. Conflicted files get their own section: they are in the index but in no possible commit, so listing them as staged reads as done. The primary commit action chooses from the staged state at execution time: if anything is staged, it commits exactly that index; if nothing is staged, it stages and commits every change, including New files. The chevron beside Commit holds the explicit variants: Commit all changes (which widens an existing staged scope), Amend last commit, a sticky Sign-off trailer, and Undo last commit. Amend and Undo each confirm against the exact commit, and each says separately when that commit is already on the upstream, because rewriting it there makes the branch diverge.
- **Content editing** keeps the normal diff as the default and can replace it with one working-copy editor opened from a file menu. The host reads regular UTF-8 files up to 1 MiB through fixed repository and parent-directory handles without following links; the editor keeps UTF-8 BOM, LF/CRLF choice, and final-newline state, and leaves mixed-line-ending files read-only rather than normalizing them. On Unix hosts, Save preserves file mode bits, rechecks the exact bytes read earlier, synchronizes a same-directory temporary file, verifies that its directory entry still names the open file, and atomically replaces the target through the fixed parent handle. On Windows, the snapshot declares Save unavailable before editing and shows the host's reason, because the path-based API that preserves ACLs and attributes cannot satisfy the same handle-relative containment boundary. Save refreshes the repository but never stages the file.
- **Stash** lists entries and the files each contains, New files included and marked. Stashing asks what goes in — tracked changes, New files as well, or the index alone — and takes an optional label. Push, apply, pop, and drop use a pinned stash identity; Drop and Drop all require a confirmation because the data lives on no branch. Drop all is pinned to the stash list its confirmation showed: if the stack differs when the command runs, nothing is dropped.
- **Work trees** lists every checkout registered with the repository, including paths outside the scan roots. You can add or remove a tree and prune stale registrations. Ordinary removal lets Git refuse when files would be lost; force removal is a separate explicit action.
- **Graph** draws commits across local and remote branches and tags. Expanding a commit shows its message, parents, author, refs, and per-file churn. More history loads as you scroll.

Previous and next repository controls in the Details header, and ⌘[ / ⌘] (Ctrl+[ / Ctrl+] on Windows), step through the list's visible order; they are guarded exactly like closing, so unsaved editor text asks first. With only Edits selected, a commit that leaves the repository clean moves Details on to the next repository in that filter. The commit box is shown with Changes only, not under Stash or Work trees, and its draft survives switching. The Work trees tab counts linked work trees, the same number as the list row. The diff, stash and work-tree panes show a loading state and, on failure, the reason with Retry.

Graph context menus provide checkout, detached checkout of a commit, create branch (optionally switching to it), tag (lightweight or annotated), archive, cherry-pick, revert, merge, rebase, reset, branch rename, publish, and both local and remote branch deletion. These are deliberate exceptions to the batch floor: every action targets exactly one repository and one named commit or branch, and every mutation has a confirmation. Hard reset, force-delete, and remote branch deletion are labelled as destructive.

A conflict stops with Git's state intact, and the repository says so afterwards. A stopped merge, rebase, cherry-pick, revert, or `git am` appears as a badge on the row and as a banner across the top of Details naming the operation, how many files still conflict, and offering Continue, Skip, and Abort — each confirmation spelling out the exact Git command before it runs. Continue stays unavailable until every conflict is resolved and staged, which is the same Stage button the Changes pane always had. The operation is never taken from the confirmation: Git's own markers are read immediately before acting, so a dialog left open while the state moves stops instead of acting on whatever is there now.

A branch checked out by another worktree is shown but unavailable for checkout. Worktrees that share a Git directory are treated as one family for network serialization and remote checks, while each checkout keeps its own row, branch, changes, and selection. The exception is the agent checkouts Claude keeps in a repository's `.claude/worktrees` folder: they get no row and appear only in that repository's work tree count and in **Work trees**. The count includes only checkouts that still exist on disk; a stale registration is listed in **Work trees**, where it can be pruned.

### Live state and background checks

Local file watching is on by default. Native file events are matched to known repositories, filtered through each repository's own ignore rules, debounced, and converted into read-only `--probe` calls. When the operating system reports that it dropped events, every watched repository is probed again. Watching stops while the window is hidden to avoid a permanent recursive filesystem cost; showing the window starts it again and refreshes every known repository.

Periodic remote checks are also on by default. The background pass uses `git ls-remote`: it downloads no objects and writes nothing to `.git`. It notifies only when a repository newly becomes behind. When the window is shown, flagged repositories are fetched so a yes/no signal becomes an exact `↓N` count. Optional auto-pull replaces that fetch with a clean fast-forward-only pull; it leaves dirty and diverged repositories alone.

On macOS the behind count appears as a Dock badge. On Windows it appears in the window title. GitDash tracks when it last heard from each repository's remote: the later of the last fetch on record and a background check this session that found the checked-out branch up to date. The Pull and Sync tooltips and the remote line of the Details header always state it. A two-line List row marks it only when it is older than 24 hours or no fetch is on record: a small cloud under the commit age with the age in one unit (`3d`), or a dash when there is no record, and the sentence on hover. The mark sits inside the time column, so it never narrows the repository name or branch; one-line rows and Cards leave it to the tooltips. A manual Fetch always contacts the network immediately; the Rescan shortcut only re-discovers and rereads local repositories.

### Workspaces, manifests, and launchers

A workspace is a named repository scope, built from explicit members, stable rules, or both. It narrows list counts and batch operations but does not narrow machine-wide background checks, file watching, or saved selection state. Rules may use stable properties such as account, folder, path, and remote text; volatile ahead/behind/dirty state remains a filter.

Export writes a human-readable TSV manifest of repository relative path, clone URL, and branch. Linked worktrees get their own records. A repository whose path a manifest line cannot hold is skipped, and export names each skipped path with the reason. Restore previews and then clones only missing repositories; existing destinations are skipped and never overwritten. When every listed destination is already present, the all-clear report closes after three seconds unless you interact with it. Lines the engine refuses are listed with its reason while Restore is still offered for the rest, and after a real restore a report lists every line that was not restored. A failed, empty, or malformed preview, or one with nothing to clone, stays open and never offers Restore. Restore refuses a manifest line whose path would leave the root, reports it as failed, and still restores the other lines; a dry run exits 1 when any line is refused. A manifest describes one scan root, so export each independent root separately.

**Show Git output** in the header menu lists every engine call this session made, newest first, with how long it took. The session log retains a structural stdout summary rather than raw command output, and removes capability values plus credentials, queries, and fragments from recorded URLs. Turning on tracing records the individual Git commands behind each call after the same redaction; it stays off by default because it costs a line per Git process, and a scan of several hundred repositories is several thousand of them.

Repository menus can open the local editor, terminal application, file manager, and recognized remote web page, or copy path and remote values. **Fetch all remotes** reaches every remote the repository has configured, one pinned fetch each, where the toolbar's Fetch reaches each selected row's own upstream. **Clone a repository** in the header menu is the other way a repository joins the list, beside restoring one from a manifest. GitDash detects common editors and terminals on both platforms. **Chat with Claude Code/Codex** starts the provider's native interactive CLI inside the embedded terminal after a repository-specific confirmation; that native process uses its own permissions and configuration.

**Publish local project** handles the opposite direction for a committed repository that has no configured remote or upstream. It can attach a supplied empty clone URL, or ask an installed and authenticated GitHub CLI (`gh`) to create an explicitly public or private empty repository first. GitDash verifies the destination is empty, pins the reviewed branch and HEAD, adds `origin`, and performs one expected-old push that cannot replace a different remote commit, followed by upstream setup. A proven pre-creation failure returns to editable setup; an ambiguous create or a repository that cannot be verified for attachment stops for explicit inspection instead of automatically creating or attaching again. GitHub authentication creates the hosted repository; Git/SSH or Git credential configuration still authorizes the push itself.

### Terminal and agents

The Details dock contains a genuine pseudo-terminal, not a pipe, so prompts, colors, resizing, Ctrl-C, and interactive programs behave normally. Sessions are keyed by repository and survive closing the detail view until ended or the app quits. The external terminal launcher remains available for longer sessions.

The Agent pane stores a conversation per repository and streams answers, tool calls, status, reported token use, and cost. It supports two local CLI agents—Claude Code and Codex—and text-only model endpoints for Anthropic, OpenAI, Gemini, and OpenAI-compatible servers such as Ollama, LM Studio, OpenRouter, and vLLM. GitDash discovers local agents but does not install or authenticate them. API keys are stored in a user-only `agent-keys.json` file beside settings and never enter the WebView.

Local agents use provider-specific safety models:

- Claude Code **Read only** has file-reading tools, **Can edit** adds file editing, and **Can run** adds a shell guarded against Git-changing commands. The shell guard catches mistakes but is not an operating-system sandbox.
- Codex **Read only** runs in a read-only operating-system sandbox. **Can edit** uses a network-disabled workspace-write sandbox confined to the repository, where Git history changes are technically possible.
- Writable or shell-capable tiers require a per-repository disclosure. A shell-capable tier restored from an earlier session has not been through that disclosure in this one, so once providers have loaded, and again when a message is sent, it is lowered to the provider's starting tier. The repository's `.claude/` settings are opt-in because they may contain executable hooks.
- Direct model endpoints receive no tools: they are text in, text out.

Native interactive CLIs started in the Terminal pane are outside these Agent-pane tiers. Their own trust prompts, project configuration, hooks, and permissions apply, and the UI labels that boundary while the process is running.

### Keyboard shortcuts

| macOS | Windows | Action |
|---|---|---|
| ⌥⌘G | Ctrl+Alt+G | Globally show/focus GitDash; hide it when already focused |
| ⌘F | Ctrl+F | Focus search |
| ⌘R | Ctrl+R | Rescan configured folders |
| ⌘A / ⇧⌘A | Ctrl+A / Ctrl+Shift+A | Add every visible actionable repository to the selection / remove the current view from it |
| ⌘P / ⇧⌘P | Ctrl+P / Ctrl+Shift+P | Push the selected repositories in the current view / every pushable repository in it |
| ⌘S / ⇧⌘S | Ctrl+S / Ctrl+Shift+S | Save the focused GitDash file editor; otherwise Sync the selected repositories in the current view / every actionable repository in it |
| ⌘L / ⇧⌘L | Ctrl+L / Ctrl+Shift+L | Pull the selected repositories in the current view / every actionable repository in it |
| ↑ / ↓ | ↑ / ↓ | Move repository focus through List rows or spatially between Cards; move through other lists, tabs, and menus as appropriate |
| ← / → | ← / → | Move repository focus spatially between Cards or within a control that owns horizontal navigation |
| Home / End | Home / End | Move to the first or last repository item, list entry, tab, or menu item as appropriate |
| Enter | Enter | Open Details for the focused repository; otherwise open or activate the focused item or enabled safe confirmation action |
| Space | Space | Toggle the focused repository's selection exactly like its batch checkbox, or activate the focused control |
| ⇧F10 | Shift+F10 | Open the focused repository's context menu |
| ⌘1 / ⌘2 | Ctrl+1 / Ctrl+2 | Details: Content / Graph |
| ⌥⌘1 / ⌥⌘2 / ⌥⌘3 | Ctrl+Alt+1 / Ctrl+Alt+2 / Ctrl+Alt+3 | Details: Changes / Stash / Work trees |
| ⌘[ / ⌘] | Ctrl+[ / Ctrl+] | Details: previous / next repository in the list's visible order, except while an editor or terminal has focus |
| ⌘J | Ctrl+J | Toggle Agent/Terminal dock |
| ⌘⏎ | Ctrl+⏎ | Commit or send from the focused composer |
| Escape | Escape | Cancel or close the frontmost layer |

The unshifted Push, Sync, and Pull shortcuts act on the current repository while Details is open; the focused GitDash file editor owns ⌘S/Ctrl+S as Save, and the shifted fleet variants remain dashboard-only. Text fields, the terminal, and agent/commit composers retain their editing keys. On macOS, the Remote application menu exposes the contextual Save / Sync command and the transfer shortcuts, ⌘W hides the window without quitting, ⌘Q quits, and standard editing shortcuts come from the native application menu.

## Command-line guide

The standalone engine uses the same logic as the app. Its detailed built-in help is available through:

```bash
gitdash --help
```

With no operation flag, `gitdash` scans the configured roots, prints every repository with its remote ownership and state, and asks which numbered repositories to update under the Pull policy. Choose all, a list such as `1,3 5-7`, or the named sets `dirty`, `behind`, and `ahead`; `n` or `q` cancels. `gitdash --dry-run` prints the plan without reaching the confirmation.

Result glyphs are `✔` completed, `=` no action needed, `!` needs a decision, and `✗` failed. Exit code 1 means an operation failed and 2 means invalid arguments. Git operations run without credential prompts and use a per-repository network timeout, 120 seconds by default.

### Scope and execution

| Option | Purpose |
|---|---|
| `--root <dir>` | Scan a folder; repeat for multiple roots |
| `--max-depth <N>` | Discovery depth, default 6 |
| `--repo <path>` | Target an explicit repository; repeatable and avoids tree discovery |
| `--jobs <N>` | Local scan concurrency |
| `--net-jobs <N>` | Network concurrency, default 8 |
| `--timeout <seconds>` | Per-repository network timeout |
| `-n`, `--dry-run` | Preview any operation without writes |
| `-y`, `--yes` | Skip interactive confirmation for scripts |
| `--json` | Emit the JSON contract used by the desktop app |
| `--quiet` | Log without terminal output; requires `--yes` |
| `--notify` | Post a macOS failure notification |
| `--trace-git` | Write every Git invocation to stderr as it finishes; a diagnostic only |

`--fetch-all-remotes` loops the configured remotes with the same pinned refspec `--fetch-only` uses, rather than running `git fetch --all`: with `--all` the destinations come from `remote.<name>.fetch` in the repository's own config, which is the widening the batch fetch's empty refmap exists to prevent. `--clone` and `--restore` are the only two operations that create a repository, and both leave an existing destination alone rather than overwriting it.

`--trace-git` prints one line per Git process — `[git] <ms>ms <exit> <dir> -- git <args>` — on stderr, never stdout, so the JSON contract cannot be disturbed by it. It changes nothing about what runs. The desktop's Git output pane is this flag with a switch on it.

`--repo` accepts a repository root, subdirectory, relative path, or symlink and resolves it once. Read commands use that target directly. `--json` changes output format, not the selected action: `--json --repo <path>` by itself follows the default Pull path, while `--probe --repo <path>` is the read-only targeted state query. Mutating scripts should pair explicit repositories with an explicit operation and begin with `-n`.

### Remote operations

| Option | Purpose |
|---|---|
| `--pull` | Fetch and fast-forward behind-only repositories; the default update action |
| `--push` | Push ahead-only branches without force |
| `--sync` | Fast-forward behind-only and push ahead-only; report divergence |
| `--fetch-only` | Refresh remote-tracking state without moving the local branch or worktree |
| `--fetch-all-remotes` | One pinned fetch per configured remote of one repository |
| `--clone <url>` | Clone one repository into the first root; `--clone-into <name>` picks the directory |
| `--checkout <branch>` | Switch one explicit repository; a remote-only branch becomes local and tracking |
| `--pull-dirty` | Let Git attempt a safe in-place fast-forward around local changes |
| `--auto-stash` | Preserve tracked work through a fast-forward using a pinned stash |
| `--push-access auto|readonly|writable` | Set or clear the access mark of the remote the current branch tracks; a branch with no remote upstream is refused |
| `--push-read-only` | Push a repository recorded read-only anyway; accepted only with `--push` or `--sync` and exactly one `--repo` |
| `--no-push-access-probe` | Disable Fetch's one-time push-access probe and config write |
| `--expected-state …` | Guard a confirmed plan with exact branch, remote/ref, and commit identities |

Examples:

```bash
# Read the complete listing
gitdash --root ~/Code --json

# Preview, then fast-forward two repositories
gitdash --repo ~/Code/a --repo ~/Code/b --pull -n
gitdash --repo ~/Code/a --repo ~/Code/b --pull -y

# Refresh remote knowledge without integrating it
gitdash --repo ~/Code/a --fetch-only -y

# Publish one ahead-only branch
gitdash --repo ~/Code/a --push -y

# Apply the four-way topology state machine to a selected set
gitdash --repo ~/Code/a --repo ~/Code/b --sync -y
```

The engine holds one lock over bulk network operations, so concurrent Pull, Push, Sync, and Fetch batches do not race. Read operations and local writes such as commit, stash, and checkout do not take that global lock; Git's own repository locks remain in force.

### Read and inspect

| Option | Purpose |
|---|---|
| `--probe` | Re-read explicit repositories and emit `Repo[]` JSON without network or discovery |
| `--trust` | Add one `--repo` to global `safe.directory`, using the path Git named, then verify Git opens it. Writes with `-n` omitted |
| `--remote-check` | Use `ls-remote` to answer whether remote commits are new; no download or `.git` write |
| `--ignore-paths` | Emit each repository's ignored paths for the file watcher |
| `--path <pattern>` | Rank matching repository paths for shell navigation |
| `--detail <path>` | Repository changes and structured commit graph |
| `--graph-limit <N>` | Commit count for `--detail`; `0` loads all |
| `--diff <path>` | Structured working-tree diff; add `--diff-staged` for the index |
| `--diff-file`, `--diff-context`, `--diff-rev`, `--diff-max-bytes` | Narrow or size a diff |
| `--show <path> --show-sha <sha>` | Full commit metadata and per-file churn |
| `--worktrees <path>` | List all worktrees registered with a repository |
| `--report` | Plain-text repository/change report with recent commit-message examples |
| `--report-all`, `--report-diff`, `--out <file>` | Expand or redirect a report |

Examples:

```bash
gitdash --probe --repo ~/Code/a --repo ~/Code/b
gitdash --detail ~/Code/a
gitdash --diff ~/Code/a --diff-staged
gitdash --show ~/Code/a --show-sha abc123

# Shell helper: cd to the best-ranked match
gd() { local d; d=$(gitdash --path "$1" | head -1) && [ -n "$d" ] && cd "$d"; }
```

### Changes, stash, and history

| Option | Purpose |
|---|---|
| `--stage <path>` / `--unstage <path>` | Change the index in one repository; repeatable. Unstaging is refused for a file Git still reports as conflicted |
| `--unstage-conflicted` | Allow that refused unstage; it drops Git's record of the conflict |
| `--stage-all` | Run the equivalent of `git add -A` |
| `--stage-all-if-empty` | Commit existing staged changes, or run `git add -A` first only when nothing is staged |
| `--discard <path>` | Plan a working-tree-only discard for exact repository-relative paths; repeatable and read-only until confirmed |
| `--undo-discard <recovery-id>` | Plan restoration from the recovery record created by a confirmed discard |
| `--confirm-discard <token>` | Apply the exact discard or undo plan bound to this state token; discard creates recovery by default, and changed state refuses the write |
| `--discard-without-recovery` | With a confirmed discard, explicitly omit private recovery creation; GitDash Undo is unavailable |
| `--list-discard-recoveries` | List durable GitDash discard recoveries for one linked worktree |
| `--drop-discard-recovery <recovery-id>` | Forget one reviewed recovery only with its exact `--expected-recovery-oid` compare-and-delete guard |
| `--commit <message>` | Commit the complete index of one repository |
| `--amend` | Replace the branch tip. Alone, it keeps the message. Add `--expected-head <oid>` to stop if the reviewed tip changed |
| `--signoff` | Append a Signed-off-by trailer |
| `--stash list|push|apply|pop|drop|clear` | Manage one repository's stash stack; `clear` drops every entry |
| `--stash-index`, `--stash-sha` | Select and pin a stash entry |
| `--expected-stashes <sha,sha,…>` | With `--stash clear`: the full shas `--stash list` showed, top first; if the stack differs, nothing is dropped |
| `--stash-message`, `--include-untracked`, `--stash-staged` | What a stash push takes with it |
| `--prune-branches` | Report safely deletable local branches |
| `--prune-apply` | Apply the safe branch-cleanup report |
| `--create-branch`, `--delete-branch`, `--tag` | Explicit branch/tag history actions |
| `--checkout-new` | `--create-branch` also switches to the new branch |
| `--rename-branch <old> --to <new>` | Rename a local branch with `git branch -m` |
| `--publish-branch <name>` | Publish an exact `--expected-local-oid`, with `-u`; `--to-remote` picks one of several and the destination must match `--expected-remote-oid` or `--expect-remote-absent` |
| `--publish-project <branch>` | Attach an empty `--remote-url`, verify `--expected-head`, and publish the current branch; `--to-remote` defaults to `origin` |
| `--delete-remote-branch <remote/branch>` | Delete only the exact `--expected-remote-oid`; a moved branch and all local branches are untouched |
| `--tag-message <text>` | Makes `--tag` an annotated tag object |
| `--delete-tag <name>` | Delete a local tag; a pushed tag stays on the remote |
| `--checkout-commit <sha>` | Check out one commit with a detached HEAD |
| `--archive <ref> -o <path>` | Write the tracked files at a commit into a zip or tar |
| `--cherry-pick`, `--revert`, `--merge`, `--rebase`, `--reset` | Explicit single-repository history actions |
| `--resume continue|skip|abort` | Finish, skip or abandon a stopped merge, rebase, cherry-pick, revert or `git am` |
| `--expected-operation <name>` | Stop `--resume` if the repository is no longer in the operation you confirmed |

History actions require exactly one `--repo`. Merge and Rebase reject staged content before planning, protect New and ignored-file collisions, pin the confirmed commits, and stop visibly on conflicts. Branch cleanup uses safe deletion; `--force-delete` and hard reset are separate destructive spellings. Push remains non-force after every history operation. Branch publication and remote-branch deletion add exact expected-old leases: a destination created or moved after confirmation is retained, while an exact prior partial publication can be verified and completed.

Amend and Undo last commit rewrite only the branch tip and only on an explicit press. The previous commit stays reachable — in the reflog after an amend, as `ORIG_HEAD` after the soft reset that undoes one — and the desktop confirmation says so, and says separately when the commit being rewritten is already on the upstream.

`--resume` never takes the operation's name from the caller: Git's own markers are read immediately before acting, so a confirmation written about a merge cannot run `git rebase --abort` because the state moved in between. An interrupted `git am` is told apart from a rebase — the two share a state directory — so the way out offered is one Git will accept. Every scan reports a stopped operation and its conflicted files on the repository row, so a half-finished rebase no longer looks like an ordinary dirty tree.

```bash
gitdash --repo ~/Code/a --stage src/a.rs --stage src/b.rs
gitdash --repo ~/Code/a --commit "fix: explain the change"
gitdash --repo ~/Code/a --amend                     # keep the message, add what is staged
gitdash --repo ~/Code/a --stash list
gitdash --repo ~/Code/a --merge origin/main -n
gitdash --repo ~/Code/a --resume abort -n
```

### Manifests and worktrees

| Option | Purpose |
|---|---|
| `--export` | Emit a TSV manifest; combine with `--out <file>`. A repository a line cannot hold is skipped and named with its reason |
| `--restore <file>` | Clone missing repositories and recreate recorded worktrees; a line whose path would leave the root fails alone, and a dry run exits 1 if any line is refused |
| `--worktree-add <path>` | Add a worktree to one repository |
| `--worktree-branch <name>` | The branch it checks out — existing, remote-only, or created if the name is free |
| `--worktree-from <ref>` | Where a newly created branch starts; not for one that already exists |
| `--worktree-remove <path>` | Remove a clean worktree |
| `--worktree-force` | Explicitly override Git's dirty-worktree refusal |
| `--worktree-prune` / `--worktree-prune-apply` | Report or remove stale registrations |

```bash
gitdash --root ~/Code --export --out ~/repos.tsv
gitdash --root ~/Code --restore ~/repos.tsv -n
gitdash --root ~/Code --restore ~/repos.tsv -y

gitdash --repo ~/Code/a --worktree-add ~/Code/a-release --worktree-branch release
gitdash --repo ~/Code/a --worktree-remove ~/Code/a-release
```

Restore only fills missing paths. It never turns a machine into an exact mirror and never overwrites an existing destination. Worktree pruning removes stale registration data, not files.

### Arbitrary Git commands

`--exec <git arguments…>` runs `git` directly in every selected repository. It must be the final GitDash option because every remaining argument belongs to Git, and real execution requires `-y`:

```bash
gitdash --repo ~/Code/a -n --exec log -1 --oneline
gitdash --repo ~/Code/a -y --exec fetch --all --prune
```

This is the deliberate escape hatch: the engine's fast-forward, no-force, and safe-delete guarantees do not describe an arbitrary command supplied by the caller. It invokes Git directly rather than a shell, but the Git subcommand itself is the caller's responsibility. The desktop interface does not expose this option.

### Output, settings, and logs

The JSON contract is declared in Rust and generated into `app/src/client/generated/engine/`. Repository records include display fields, exact branch/remote/ref/commit identities, working-tree and diff totals, bounded structured change paths with recognized rename sources, rename-detection completeness, stash summaries, branch lists, other local branches holding commits their remote lacks (`unpushedBranches`), push access and the remote it is about (`pushAccessRemote`, empty when the checked-out branch tracks no remote branch), the time a fetch last reached a remote (`lastFetch`, 0 when no record survives), and worktree-family identity. Operation results contain path, status, message, count, the optional `gitSays` / `reason` / `advice` fields described above, and optional operation-specific data. Streaming operations flush one object as each repository completes, possibly in completion order.

Environment variables `GITDASH_ROOT`, `GITDASH_MAX_DEPTH`, `GITDASH_TIMEOUT`, and `GITDASH_LOG_DIR` override CLI defaults. Every operation is written to the run log with its time, its result, and Git diagnostics after reviewed clone URLs and captured remote endpoints are redacted; the log rotates after 2 MB. `gitdash --log-dir` prints the directory and exits, which is also what the desktop's ⋯ menu opens:

- macOS: `~/Library/Logs/GitDash/gitdash.log`
- Windows: `%LOCALAPPDATA%\GitDash\logs\gitdash.log`

Desktop preferences and transcripts live under `%APPDATA%\io.github.alexbmaximum.GitDash\` on Windows and `~/Library/Application Support/io.github.alexbmaximum.GitDash/` on macOS. The app can adopt settings from a previous installation on first launch.

## Source guide

The three runtimes use ownership trees with explicit inward dependencies:

```text
core:       application -> features + domain + support; features -> domain + git + support
interface:  app -> pages -> widgets -> features -> entities; effects -> client
host:       bootstrap -> ipc + application + adapters; ipc/adapters -> application; adapters -> platform
```

`interfaces/cli` is the engine's inbound adapter, while `client` and `shared` are the
interface's way to Rust and its business-free foundation. The complete allowed dependency graph is
defined in `ARCHITECTURE.md`.

| Area | Responsibility |
|---|---|
| `core/src/support/` | JSON, thread pool, lock, logging, paths, time, notifications |
| `core/src/git/` | The only engine boundary that starts Git processes |
| `core/src/domain/` | Stable cross-feature repository and operation concepts |
| `core/src/features/` | Vertical capabilities, each owning its queries, commands, models, and policies |
| `core/src/application/` | Typed dispatch, targeting, scheduling, presentation, and cross-feature use cases |
| `core/src/interfaces/cli/` | Argument grammar and help; produces a typed application request |
| `app/src/entities/` | The interface's view of the Rust client, and the pure rules not yet moved to `shared/rules/` |
| `app/src/features/` | User capabilities and their scoped state/controllers |
| `app/src/widgets/`, `app/src/pages/` | Cross-feature regions and complete window surfaces |
| `app/src/client/` | The one way to Rust and the shell: the Rust client's commands, this page's copy of its state, the terminal stream, window calls and generated contracts |
| `app/src/app/` | Bootstrap, lifecycle, subscription, and controller composition |
| `shared/rules/src/` | What GitDash decides and what it says: pure functions with no files, clock or state |
| `shared/client/src/` | The repository list, Details session, dialogs, operation lock, receipts and settings on one thread; native use cases and ports |
| `shared/adapters/src/` | Sidecar, PTY, watcher, storage, provider implementations, and OS process policy |
| `app/src-tauri/src/` | Generated command translation, assembly, and Tauri implementations |

Read/write boundaries live inside each engine feature: queries do not depend on commands, while commands retain the mutation guards for that capability. The release engine has no runtime crate dependencies. Its hand-written JSON and standard-library thread pool keep the standalone binary portable to a machine with only Rust and Git.

Rust types are the source of truth for engine JSON and TypeScript shapes. Tauri commands and agent event/capability types are generated from the host. `app/src/client/generated/` is therefore output, not a second declaration. `ARCHITECTURE.md` and the `ARCHITECTURE.md` beside each crate contain the detailed placement and dependency rules.

Both apps use the same restrained iOS 27-inspired visual language: the Windows interface as flat
semantic WebView controls rather than simulations of WinUI, the Mac app as SwiftUI drawn to the same
geometry (`mac/ARCHITECTURE.md`). The Windows interface's colors and presentation roles come from
variables under `app/src/app/styles/`. The interface keeps one mutable application change signal observed through
`useSyncExternalStore`, but state and behavior belong to composed feature/page controllers rather
than one global feature owner. The file watcher normalizes Windows-native paths before matching
them against Git's forward-slash top-level paths.

Every agent provider implements the application-owned `Provider` port and emits the same `AgentEvent` vocabulary. Provider-specific flags and defensive foreign-wire decoders stay in adapters; the adapter safety floor verifies the promised tier immediately before a process is spawned. Agent turns and native interactive CLIs share one repository occupancy invariant owned by their common assistant application parent.

## What a result carries

Every operation returns a one-line receipt, and when there is more to say it carries that
too. `message` stays the summary a listing can show per row. `gitSays` is Git's own output
for the operation's command, verbatim, capped at 8 KiB as head plus tail — Git opens with
the complaint and closes with its summary, and dropping either end loses the half you need.
`reason` names a recognized situation and `advice` explains it, both present only when the
engine is certain. Three reasons come from state it computed — `diverged` from commit
counts, `timeout` from the deadline it set, `upstreamGone` from a ref it resolved — and four
from a phrase no other situation can produce: `overwrite`, `remoteRejected`, `lock`, `auth`.
Everything else travels with no reason at all, its message untouched and Git's refusal
relayed unchanged, so an agent switching on `reason` should treat its absence as the common
case rather than as an error.

In the desktop, a receipt with more to say becomes pressable and opens what Git said, the
advice, and the act that answers it. On the command line, advice prints as one dim line
under a `!` or `✗` row; the transcript goes to the run log and to `--json`, never inline.

## Known limitations

- GitDash rechecks confirmed identities, but a separate terminal or IDE can still start a Git operation in the narrow interval before Git acquires its own locks. Avoid concurrent history operations on the same worktree.
- File Save serializes GitDash's own repository operations and rechecks content immediately before writing, but portable filesystems provide no cross-process content lease. On Unix, a non-cooperating same-directory writer can still win the narrow interval between Save's final target-content or temporary-file identity check and its handle-relative rename. The rename does not follow a substituted symbolic link or write through it to an external target, but a substituted in-repository entry can win that race; post-commit read-back warnings report the state GitDash then observes. Reopen the file after concurrent external editing.
- Discard and recovery-backed Undo are available on macOS and Linux. They keep Git and filesystem work on one opened repository identity and use no-follow, handle-relative path mutations, but their final content check is a compare-and-stop guard rather than a cross-process filesystem CAS. A non-cooperating writer can still replace an in-repository entry in the narrow interval before `renameat` or `unlinkat`; reopen the plan after concurrent external editing. Discard without recovery applies a multi-path plan through individually guarded writes, so a path changed before a later failure remains discarded without GitDash Undo. Other platforms refuse during planning, before creating a recovery ref or changing the worktree.
- Working-file editing is read-only on Windows. Reads retain the repository-bounded, no-reparse capability, but GitDash does not offer Save because Windows' metadata-preserving replacement API is path-based and cannot satisfy the host's handle-relative containment boundary.
- Batch Push and Sync plans pin the configured remote name and ref, not later edits to transport URL, `pushurl`, or URL rewrite settings. Reopen a confirmation after changing remote configuration.
- Ordinary non-force Push has no force-with-lease expected-old check. A concurrent remote change is normally rejected, but remote history should not be rewritten while a Push or Sync plan is open.
- Batch Push requires an existing upstream. A new branch in an established clone is published one repository at a time with **Publish branch** (`--publish-branch`). A committed repository with no remote uses **Publish project** (`--publish-project`) with an empty remote URL or GitHub CLI creation.
- Project publishing does not initialize a plain folder or create the first commit. Initialize and commit it first; the current branch must have a stable HEAD, no upstream, and no configured remotes.
- Project publishing compare-and-stops on the target branch, but Git has no atomic lease over the remote's entire ref namespace. Do not initialize the same empty remote elsewhere while publishing; a concurrently added unrelated ref is detected by post-verification, after the reviewed branch may already have been added.
- Conflict recovery is Continue, Skip, and Abort over Git's own state. There is no three-way merge editor: conflicted files are resolved in your editor — opened from the file's own row — and staged here.
- Recognized failure reasons are deliberately few. A phrase that another situation could also produce carries no reason and no advice, because guidance built on a wrong reading is worse than none.
- Repositories deeper than `--max-depth` are counted and reported, not scanned. Add such a folder directly to include it.
- A repository Git refuses to open is listed as unavailable with Git's reason and takes part in no batch. Only an ownership refusal can be cleared from inside GitDash, one repository at a time and after a confirmation showing the exact line; a broken gitdir pointer or a permissions wall is reported and left alone, because no exception would lift either. Trust is never granted as a pattern and never across a tree, and the receipt carries the command that undoes it.
- On Unix, counts preserve arbitrary Git pathname bytes, but JSON and the desktop use UTF-8 strings. A path with ill-formed UTF-8 can be displayed lossily and cannot be reliably round-tripped by a path-targeted preview or action; use Git directly for such names.
- Auto stash can leave a conflict or restore contents without their former staged state. The exact stash remains as the backup and the result explains the next step.
- SSH alias resolution reads `~/.ssh/config` — `Host` patterns, `HostName` with `%h`, and `Include` — but does not evaluate `Match` criteria, hostname canonicalization, or the system-wide client configuration; an alias declared only there keeps its literal spelling. `GITDASH_SSH_CONFIG` points resolution at another file, or disables it when set empty. A workspace rule that names an alias-spelled account (`github-secondary/owner`) matches nothing once the host resolves; reselect the account to rewrite the rule.
- If a symlinked scan root shows no repositories, add its resolved folder instead. On macOS this can affect paths such as `/tmp`, which resolves to `/private/tmp`.
- The default scan root is `~/Code`; choose a different folder on machines organized elsewhere.
- GitDash ships no agent and no model access. Local providers require their own installation and login; API usage is billed by the configured endpoint. Each turn replays visible conversation context, so long threads cost more.
- Claude's shell deny list is a mistake guard, not a sandbox. Codex's writable sandbox confines filesystem writes but permits Git changes inside the selected repository. Direct API providers have no tools.
- Local macOS packages are not notarized, Windows packages may trigger SmartScreen, and macOS artifacts are architecture-specific.

## Removing GitDash

GitDash installs no login item or background service. Remove the application and its settings/log directories listed above. A clone may retain optional push-access values in `.git/config`: one `remote.<name>.gitdash-pushaccess` per remote, cleared with `git config --unset remote.<name>.gitdash-pushaccess`, and possibly the older per-clone `gitdash.pushaccess`, cleared with `git config --unset gitdash.pushaccess`, from that repository if desired.
