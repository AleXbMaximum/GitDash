# Client architecture

`gitdash-client` holds what GitDash remembers and coordinates, independent of any framework or
operating system. It touches no file, process or network; everything outside reaches it through a
port that an adapter implements and a shell hands in. What it decides and says comes from
[`gitdash-rules`](../rules/ARCHITECTURE.md). A shell uses `api` and `ports`, and the compiler keeps it to
those and the public `features` named below.

```text
shell ──> api ──> window ──> features ──> dialogs, operations ──> engine, settings ──> store ──> ports
```

Three files of `store/` look up at everything above: `state.rs` holds one field per owner, `derived.rs`
makes the views, and `router.rs` carries what one owner's work means for another. Nothing else in
`store/` knows a capability.

| Tree | Ownership |
|---|---|
| `api/` | What a shell calls and receives: `Client`, the patches that keep its copy current, and the types inside them. One file per capability holds its intents and its views, and `intent.rs` joins the intents. A shell calls `attach` when its interface starts and `send` for everything else |
| `store/` | The one thread all state lives on, the turns it takes, and the workers that do anything slow |
| `operations/` | What may change a repository, and what happened when it did. `gate.rs` is the only caller of the engine |
| `engine/` | Classifying an engine call as a read or a write, running it, logging it, and removing its secrets |
| `settings/` | The settings file: its version, the fields this build does not know, and when it must not be written |
| `dialogs/` | The one dialog that can be open, and the numbers that make a late plan apply to nothing |
| `window/` | What is open: the Details session and what it has read, whether the window can be seen, the global shortcut |
| `ports/` | One module per outside thing: the trait an adapter implements, its `Shared*` alias, and the wire contracts that cross it. `agent_provider` also carries `Turn`, because it is part of the provider signature |
| `features/agent_chat/` | Providers and their settings, conversations and their transcripts, starting a provider's native interactive CLI, and the per-repository occupancy both share |
| `features/terminal/` | Which session each repository's embedded terminal has. Its bytes do not pass through the client |
| `features/credentials/` | The signed-in accounts and the one sign-in that can be open. The store itself belongs to the engine. A device code lives only in its polling task, a pasted token only in the intent that carries it, and neither reaches a view, a patch or the engine log |
| `features/repository_catalog/` | The repositories: scans and second looks, the folders they are found in, checkouts, and changes made by other programs |
| `features/repository_filter/` | What is listed and chosen: search, status, grouping, order, pins, hidden and the selection every batch uses |
| `features/workspaces/` | Named sets of repositories and the one that is shown |
| `features/remote_sync/` | Fetch, Push, Pull and Sync, including batch scope, guarded plans, remote checks and auto-stash policy |
| `features/git_log/` | The Git output pane, and the remembered switch that traces the Git commands behind each engine call. The log itself is `engine/log.rs` |
| `features/repository_trust/` | Git's directory-ownership exception: the engine's dry run read back as the question, then the grant and a second look at the repository |
| `features/repository_transfer/` | Exporting the list, restoring from one, and cloning one repository. The window picks the file or folder and sends its path |
| `features/history/` | The commit graph of the repository open in Details, drawn (lanes, colours, ref badges, columns) and sent a page at a time without the rows already sent; the commit it expands. `forget_expanded_commit` clears that after a merge or rebase (router `FollowUp::HistoryRewritten`). `actions.rs`: the open commit, branch or tag menu, the stopped-operation banner, and every history action, each asked first and run as the request its dialog showed, under a lease |
| `features/stashes/` | The stash of the repository open in Details, read when its pane asks, and the questions before changing it. Which entry is shown is Details' |
| `features/worktrees/` | The work trees of the repository open in Details, and adding, removing and pruning them; each change ends with a scan under the same lease |
| `features/working_tree/` | Stage, unstage, commit, undo last commit, discard, Undo and Forget on the repository Details has open, each under a lease; the step to the next repository after a commit; and the bounded diff previews of list rows (`preview.rs`). Confirmation tokens never leave it, and an action on no paths is never sent |
| `features/file_editor/` | The open file's whole buffer, which outlives Details moving and a page reload, and its save under a lease nested in any holder's. `mod.rs` says what the client keeps and what stays a page draft |
| `features/repository_publishing/` | The Publish local project wizard: its draft, which outlives the dialog, and the creation targets whose outcome is unknown, which are never asked for twice while the app runs |

Feature folders use the capability names of `app/src/features/`, spelled in snake_case. A port
never imports a feature, and a feature never imports another feature, with one exception: any
feature, and `window/`, may ask `repository_catalog` to read repositories again, because nearly every
action ends with that. Contract declarations may
carry serde, Specta, and optional ts-rs wire-generation annotations, and the types in `api` carry
UniFFI derives behind the `uniffi` feature, which only `mac/bridge` turns on; they do not own
transport or adapter behavior. The crate must not depend on Tauri, reqwest, notify, portable-pty,
cap-std or `gitdash-adapters`.

Every feature is private: a shell reaches each capability only through `api`.

## One thread, one turn at a time

Every change to the state happens on the store's thread, in a *turn*. A turn runs one message to
the point where it has to wait, then sends at most one patch holding everything that changed. So a
check and the act it allows, such as "nothing else is running" and "start the engine", are one step
when they are in one turn, and nothing can come between them. Anything that blocks goes to a
worker through `Ctx::blocking`, and its answer comes back as another turn.

A closure given to `Ctx::update` must not call back into the `Ctx`. A panic on this thread aborts
the process in every build: half-changed state is the one thing that must not decide what happens
to a repository.

A shell keeps a copy, and the copy is never the authority. Patches carry one revision for
everything, the first patch after `attach` is complete, and an answer (`Settled`) names the
revision that includes it, so a shell can wait until its copy shows what it was just told. No
decision here reads a shell's copy.

## What is drawn

A shell draws finished views: `CatalogView`, `ListingView`, `Row`, `OperationsView`, `DetailsView`,
`DialogView` and `WindowView`. They hold the sentences too, so two shells cannot word one thing
differently. After each turn the store makes the views whose sources changed and sends only what
differs from what it sent before. A receipt that reports success does not make the list again, and a
repository that was read again sends its own row.

Where the shell has to act rather than draw, it receives a `PlatformEffect`.

## Quit and discovery

A native quit request reaches the Store after earlier edits. The host keeps the window alive
while the client waits for a repository write or save to finish. Cancel quit withdraws the
request and leaves the write running. The client checks the retained
editor buffer even when Details moved. A failed save, warning, stale edit or unrelated question
keeps the app open. Explicit discard keeps the buffer until the reply succeeds. Approval stops
new intents and leases. Final shutdown still flushes settings and releases process resources.

The catalog persists ordered discovery requests in `pendingRoots` alongside `roots` and
`repoPaths`. A turn that frees the scan or operation gate starts pending discovery. A probe
of known paths cannot consume these requests. A failed root remains visible and waits for
Rescan, another explicit add or a restart. Removing a folder cancels its request.
`--scan-report` gives the original argument positions of unavailable roots. An empty readable
directory completes its request. During a partial scan the client preserves previously known
repositories under unavailable roots.

## Dialogs and plans

There is one dialog, and every opening goes through `dialogs/`. The capability that asks writes the content and says what the answer does, so
nothing else has to know its dialogs. Each reply, including dismissal, names the dialog number and attempt.
The client ignores stale replies. Amend and Undo capture the opening, HEAD, branch, requested
operation and confirmation words. Draft edits withdraw the question. Amend also requires the
staged delta read with the change list. The engine rechecks the checkout, tip and staged delta.
Commit and Commit all share one blocking reason, checked again when the client receives a press.
The engine refuses automatic staging over conflicts. `ApplyChange` takes a short-lived ID
from the displayed list. Rust resolves paths, discard labels and the stage or unstage direction.

A plan gets a number when its making begins. Opening a dialog, opening or leaving Details, or asking
for another plan makes that number old. A routine plan may be carried out with no dialog only while its
number is current, and taking the lease is the same step as checking the number.

`dialogs::plan::plan` is the one way a press becomes a plan: it takes the number, waits for the plan to
be made, and in one turn drops it, carries it out or shows it. A routine plan that cannot run at that
moment is shown. A dialog whose answer starts an operation is marked `when_free`: while something runs
or the list is read it is sent with `ready` false, and an answer given then leaves it open. The same
moment is `OperationsView::free`, so no interface works it out itself. Such an answer raises the dialog's
`attempt`, which is how an interface that sends one answer per opening knows that it may send another. A confirmation may offer several
peer actions; the answer names the place of the one chosen.

For confirmations and transfer plans, Rust supplies `defaultChoice` and any countdown.
Dangerous actions and peer choices never run by default. An action timer requires a safe default.
A report can close automatically. The host can interrupt a timer for input, sleep or loss of
visibility. A question that had to wait loses its countdown.

## Push, Pull and Sync

A dashboard press sends a command and the drawn `batchGeneration`. The client resolves selected,
pushable or all-visible membership, rejects a stale generation and resends the current listing.
Each row carries a `transferGeneration` for its branch, local and upstream commits, configured
remote and refs, push access and auto-stash policy. Details sends the opening as well. Batch
generations include the versions of their targets. A direct Pull checks its pre-fetch state
then allows the fetch to advance the upstream tip. A planned Pull pins its fetched target.
Changes to a checkout or push access during planning disable automatic execution. A changed
remote URL blocks that target.

Export uses a separate `workspaceGeneration` that tracks workspace identity and membership.
The save panel returns that generation, or none for all repositories, with the destination.
Keyboard focus and text editing stay local to each desktop.

`features/remote_sync/plans.rs` makes a Push or Sync plan in three steps under one lease: fetch, read
the repositories again, decide in `shared/rules`. Carrying it out takes a new lease and sends the
guards the plan was shown with, so the engine refuses a repository that has moved since.
`resolution.rs` does the same for a merge or a rebase, which is always confirmed. `checks.rs` owns the
background check: its timer, what it found, and the badge. It never writes without the setting that
allows it, and never stashes.

## The Details session

`window/details` numbers each opening and each read. An answer that belongs to an earlier one is
dropped, so the last request wins whatever order the engine answers in. Stepping follows the list as it
is drawn.

## Leases

Anything that can change a repository needs a lease, and `operations/gate.rs` refuses it before a
process starts if there is none. A lease is a workflow (a dialog with several steps), a transaction
(one change that must not be interrupted) or a run (one command or batch). A lease can be taken
inside the innermost live one and nowhere else.

- A lease stays held until every engine call made under it has exited, even when its owner has
  ended it.
- A lease belongs to the work that took it, never to an interface. An interface that attaches again,
  as a reloaded page does, ends none: what runs finishes. Only a plan still being made is dropped,
  because nobody is there who pressed for it.
- A workflow that was stopped refuses everything after the step it is on. A batch that was stopped
  tells its engine to exit.
- Which requests are writes is decided in `engine/access.rs` from the parsed request, with no
  catch-all: a new engine command does not compile until somebody classifies it. An argument list
  the engine's own parser refuses never starts a process.

## Settings

The file keeps its flat keys and gains a `version`. Keys this build does not know are written back
as they were. A file from before versions is copied aside once, a damaged one is copied aside and
replaced, and one that is newer, unreadable or cannot be copied is never written. The user is told
each time.

## Assistant occupancy

An Agent-pane turn and a provider's native interactive CLI may both modify the same repository.
Their mutual exclusion lives in `features/agent_chat/occupancy.rs`: a turn claims the repository
while it runs, and a confirmed native CLI launch takes a seat that the terminal port carries,
opaque, to the adapter. The adapter marks the seat started once the process is spawned and lets
go of it when the process ends. Claims are identity-checked on release; a seat that never started
hands the repository back to the CLI it was to replace; and cancellation never removes the other
occupant kind. The first occupant also holds the repository through the `assistant_locks` port,
before any agent process starts, so another GitDash process refuses it too; the last occupant to
leave lets go. Cancelling a turn removes no claim itself: the claim is released only when the turn
ends. On Unix, Stop signals the provider CLI's whole process group and escalates to a kill after 3
seconds, and the repository stays occupied until the CLI has been reaped, so a native CLI or
another turn cannot start in it while a stopped turn is still exiting.

## What a capability is made of

| Place | Holds |
|---|---|
| `shared/rules/src/<capability>/` | Its decisions, its sentences, and the finished views it shows |
| `features/<capability>/` | Its state, its workflow, and the dialogs it asks with (`questions.rs`) |
| `api/<capability>.rs` | `<Capability>Intent` with its `perform`, and the view it sends |

It then needs one line each in `api/intent.rs` (its intents), `api/patch.rs` (its view), and
`store/state.rs` (its field, its `restore`, and taking its view). On the wire the intents of all
capabilities are one flat list, so a `kind` may be used only once; the architecture check holds that.

Intents that act on the open repository without naming it are not in that list. They go into
`DetailsAct` (`api/details.rs`) and arrive inside `inDetails` with the number of the opening they were
pressed in, so one that comes after Details has moved on is dropped and never reaches another
repository.

## Placement checklist

1. Put state in the module that owns it, as one field of `store/state.rs`, and change it only in
   a turn.
2. Put a port in `ports/<outside thing>.rs`, and a service in `features/<capability>/` only when
   there is a use case for the service to hold. One whose every method forwards to the port under
   the same signature holds nothing, so the shell manages the port itself.
3. Make an item public only when another crate uses it.
4. Preserve assistant occupancy and provider safety invariants.
