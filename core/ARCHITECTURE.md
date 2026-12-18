# Engine architecture

The `gitdash` engine is a zero-runtime-dependency Rust binary. Its declared dependencies are
optional: `ts-rs` for TypeScript contract generation and `serde` for the `wire` feature, both
absent from release artifacts (`cargo tree -e normal` lists only `gitdash`). `serde_json` is a
dev-dependency of the wire contract test.

## Library target

`src/lib.rs` is the library `gitdash_core` and the process's composition root; `src/main.rs`
only calls `gitdash_core::run`, and no other code may. Every module stays private, so unused-code
warnings keep working. The library re-exports one named list instead: the request types
(`Invocation`, `Command` and every type inside them, with `DiffOpts`, `HistoryOp`,
`HistoryResume`, `WorktreeOp`, `StashOpts` and `StashAction` renamed where two modules share a
name), the CLI `parse` entry point, and every record and enum the engine exports to TypeScript.
That list is the only `pub use` in the engine; it names items one by one and never a module.

The `wire` feature, off by default, derives serde `Serialize` and `Deserialize` for those records
with exactly the keys, omissions and enum spellings `to_json()` writes; `contract/wire.rs`
compares the two for every record and every enum variant. `to_json()` remains the engine's only
output path. Two fields stay outside serde, as they stay outside TypeScript: `Repo`'s derived
`dirty` key, which serde neither writes nor reads, and `OpResult::extra`, whose key the caller
chooses.

Cargo output stays in `core/target`: `core/.cargo/config.toml` sets it for commands run inside
`core/`, and scripts that build the engine from `app/` pass `--target-dir`.

## Dependency direction

The source tree follows ownership rather than execution order:

```text
main ───────────────> lib::run
lib ────────────────> interfaces/cli + application + git + support
interfaces/cli ────> application/request + feature request models + domain + support
application ───────> features + domain + support
features ──────────> domain + git + support
domain ────────────> support
git ───────────────> standard library only
support ───────────> standard library only
contract ──────────> domain + feature query DTOs
```

These are allowed dependency edges, not an execution pipeline. In particular, `domain` does
not depend on `git`, `git` does not depend on `support`, and one feature never imports a
sibling feature. When a workflow needs several features, `application/use_cases` owns the
sequence; when several features share a stable fact, `domain` owns the fact.

| Tree | Ownership |
|---|---|
| `support/` | Standard-library infrastructure: JSON, pools, locking, logging, paths, terminal size, text width, time, and notifications |
| `git/` | The only production doorway to Git processes; command execution, output, URL parsing, ssh client-config alias resolution, the ssh command network commands run with, commit resolution, stopped-sequencer detection, and read-only working-tree facts are explicit modules |
| `git/credentials/` | GitDash's own credential cache: per-account scoping, the platform at-rest encryption, and the Git credential-helper protocol this binary answers. `folder.rs` names the folder every GitDash program shares, which the cache lives in and the desktop apps keep their assistant locks in |
| `domain/` | Stable repository identity, manifest records, operation outcome, status/tone, and push-access concepts |
| `features/fleet/` | Discovery, probing, and locating |
| `features/changes/` | Diff and ignore queries plus stage, discard/recovery, and commit commands |
| `features/branches/` | Pure cleanup facts, cleanup queries, and explicit checkout/cleanup commands |
| `features/history/` | Commit graph/show queries and guarded history commands |
| `features/stash/` | Stash query and command boundary |
| `features/worktrees/` | Worktree query and command boundary |
| `features/remotes/` | Read-only remote checks, access policy, family-safe transfers, and guarded single-repository branch/project publication |
| `features/manifest/` | Manifest TSV codec, entry-selection policy, and clone command |
| `features/trust/` | Git's directory-ownership refusal and the single `safe.directory` exception that lifts it |
| `features/raw_exec/` | The explicit arbitrary-Git escape hatch |
| `application/` | Typed requests, exhaustive dispatch, target binding, generic scheduling, presentation, reports, and cross-feature use cases |
| `interfaces/cli/` | argv grammar and help text only |
| `contract/` | Test-only wire/TypeScript and serde verification and generated value tables |

Module roots declare children but do not re-export them; `lib.rs`'s named list is the one
exception. Callers import the owning module's
full path, so moving a capability changes every dependency visibly and no compatibility
facade can hide a stale owner.

## Request boundary

`interfaces::cli::parse` is an inbound adapter. Flags may arrive in any order, so the parser
uses a private draft while it validates combinations. The draft is consumed before the
application sees it. The result is `application::request::Invocation`, whose `Command`
variant owns every action-specific parameter:

- diff owns its path and diff options;
- show owns its path and commit identity;
- history, stash, and worktree commands own their complete feature options;
- commit and stage own their index plan;
- discard owns its exact path list and optional typed confirmation containing the state
  token plus recovery mode;
- remote plans own their exact expected states;
- prune owns apply/remote/timeout policy;
- report and export own their output paths.

Application code never imports the CLI adapter. Dispatch matches every `Command` variant
explicitly; adding a command cannot silently fall through to listing, interactive mode, or a
batch transfer.

The coarse process lock policy lives on `Invocation` as
`requires_network_round_lock`. It describes what is protected: transfer-heavy network rounds,
not generic mutation. Local Git writes rely on Git's own repository locks.

## Read/write safety inside features

Read versus write remains a hard boundary, but it is expressed inside each vertical feature:

- `query` modules may inspect repository or network state and never mutate it;
- `command` modules may mutate and retain all existing safety guards;
- `model` modules contain feature-owned facts and pure policy;
- transfer policy remains inside `features/remotes/command/transfer`.

Feature modules may depend on another module inside the same feature, but not on a sibling
feature. Current cross-capability workflows therefore live at the application boundary:
manifest restore composes clone, probe, checkout, and worktree commands; fleet cleanup counts
compose probing with the branch cleanup query; reports compose repository facts with change
queries; interactive transfer composes scanning, terminal selection, and remote commands.

`application/execution` is capability-neutral. Batch execution receives the repository
operation as a closure. Transfer execution receives the ordinary-repository and family-fetch
operations as closures and owns only grouping, ordering, parallel scheduling, and failure
aggregation. `application/presentation/tty` performs only terminal rendering and input; it
does not scan, target, execute a feature, or send notifications.

Every Git process `git/command.rs` starts has the inherited credential-helper chain switched
off and this binary named in its place, injected per spawn through `GIT_CONFIG_KEY_n` so no
user configuration is modified and nothing lands in `argv`. Git then reaches
`git/credentials` as an ordinary credential helper — served in `run` ahead of parsing and
ahead of the single-instance lock, because Git invokes it from inside an operation that
already holds that lock. `git/` depends on the standard library only, so the platform
encryption there is raw FFI rather than a crate.

A batch operation starts one such helper per repository, all at once. On macOS they read the
keychain one at a time, under the store's lock: macOS queues a prompt for every process that
asks before the first prompt is answered, and "Always Allow" does not withdraw the others.

Only `git/command.rs` constructs a production `git` process. Each one drops the inherited
repository-location variables (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` and the others
`git rev-parse --local-env-vars` lists, except the command-scope configuration it extends), so
running the CLI from a git hook or `rebase -x` acts on the repository it was asked about.
Network commands, and only they, resolve git's own ssh choice
(`GIT_SSH_COMMAND`, then `core.sshCommand`, then `GIT_SSH`, then `ssh`) in `git/ssh_command.rs`
and append GitDash's connection options (batch mode, connect timeout, connection sharing) when
that choice is OpenSSH; any other choice is left exactly as configured, and local commands set no
ssh command. Test fixtures may invoke Git
directly to build real repositories. The OS-only production exceptions are
`support::notify`, which invokes `osascript`, and `support::lock`, which checks whether a
process is alive. Git tracing formats a redacted copy of argv and stderr; capability values,
direct endpoint operands, and credential-bearing URL spellings do not enter the trace, while the
original argv is passed unchanged to Git.

Batch transfer stays fast-forward only, never force-pushes, fetches but does not modify dirty
repositories under the protected policy, and reports divergence for an explicit resolution.
History is the narrow exception: one named repository, an exact confirmation, and guards for
the branch, refs, and commits the user saw.

Guarded discard is a responsibility-oriented subtree under `features/changes/discard/`:
`contract` owns wire DTOs, `snapshot` and `model` own exact state, `recovery` owns immutable
commits/private refs and inventory, `worktree` owns the opened-root capability and no-follow
entry traversal, `filesystem` owns byte-exact restoration, and `operation` owns plan/confirm
sequencing. On Linux and macOS, planning opens the repository root through its parent without
following the final entry. Apply and Undo keep that root open, start every Git child from the
same directory descriptor, traverse descendants through opened parent directories, and perform
replace/remove operations relative to those parent descriptors before syncing those same opened
parents. Staged regular files retain an
opened identity through rename; staged symlinks are re-read before rename. A root or ancestor
rename therefore cannot redirect a discard write outside the opened work tree. Other platforms
refuse during planning before a recovery ref or work-tree write is created.

The mode-neutral plan token binds repository identity, HEAD, index, exact path state, and the
resulting working-tree effect. Confirmation separately selects `create` or `omit` recovery mode.
Both modes recheck HEAD, conflicts, the index entry, and the byte/mode descriptor per path. The
recoverable mode writes its private ref before touching the worktree; omit mode never creates a
recovery ref and explicitly accepts that an earlier path cannot be undone if a later path fails.
Undo performs the same checks per path and once more after a temporary recovery file is durable,
before replace or remove. These guards are
compare-and-stop checks, not a filesystem content CAS: a non-cooperating writer can still change
the final directory entry in the narrow interval between the last check and `renameat` or
`unlinkat`. Recovery refs live below `refs/gitdash/discard/`, are excluded from both history graph
queries, and are forgotten only by an explicit expected-old OID compare-and-delete. A stable
third-party edit observed during a partial discard is sealed as a divergent per-path state: Undo
restores independently discarded paths, preserves and rechecks the divergent path, and keeps the
recovery for inspection or retry. Undo plans and receipts publish each path's current-state
disposition as `restore`, `alreadyOriginal`, or `preserveDiverged`; the retained discard action is
recovery context, not a proxy for that Undo effect. No discard path uses `refs/stash` or mutates
the index.

Remote writes have distinct owners under `features/remotes/command`: `branch_publish`,
`remote_branch_delete`, `fetch_all`, `project_publish`, and the family-safe `transfer` subtree.
Branch publication and remote deletion carry the caller's exact expected OIDs, query the
effective push URL, repeat that query immediately before execution, use raw-OID refspecs plus an
exact `--force-with-lease`, pass the rechecked concrete endpoint rather than a mutable remote name,
and verify that authoritative endpoint afterward. URL-pinned pushes maintain the corresponding
local tracking ref with an observed-old compare-and-stop update before setting an upstream. These
leases are compare-and-stop guards for narrowly reviewed writes; they do not weaken batch
transfer's fast-forward-only rule.

## Concurrency

Every engine-owned parallel path uses `support::pool`.

- Fleet probing, ignore queries, and cleanup-count enrichment use `--jobs`.
- Generic per-target commands, remote work, and manifest clones use `--net-jobs`; the shared
  batch executor deliberately has one concurrency budget for both local and network-backed
  operations.
- Streaming output uses one emitter lock so JSON records and delimiters remain atomic.

Network scheduling is repository-family aware. Linked worktrees share one Git database, so
fetching through every visible row would duplicate traffic and race on shared refs.
Fetch-only and remote-check group by canonical family identity plus exact configured remote
name. Remote and branch names are never inferred by splitting display strings.

Fetch-only schedules one family at a time and serializes that family's exact-remote groups,
because configured tracking namespaces may overlap. Remote-check groups by family plus exact
remote and sends those groups through the pool independently; separate remotes in one family
may therefore overlap because the operation is read-only. Pull, push, and sync remain per
worktree, but rows in one family run serially; unrelated families remain parallel.

The scope holding the global lock must end before `process::exit`. Rust does not unwind on
`process::exit`, so cleanup cannot depend on `Drop` after that call.

## Rust and TypeScript contract

Rust remains the source of truth for every fixed wire field. The DTOs currently live beside
their owning domain or feature query so the fields, JSON writer, and behavior stay together;
`contract/` independently compares emitted JSON keys with the exported TypeScript types.

All engine TypeScript and value output lands under:

```text
app/src/client/generated/engine/
```

This includes `tones.ts`. `Repo::dirty` remains a derived wire-only field and
`OpResult::extra` remains intentionally caller-shaped. Adding a fixed field is
backward-compatible; renaming or removing one requires coordinated consumers and regenerated
bindings.

`Status` comes from the single `statuses!` declaration in `domain/operation.rs`, which
generates the enum, wire spelling, and complete variant list. `Status::tone()` deliberately
has no wildcard arm, so a new status requires an explicit presentation decision.

Remote actions carry structured identity rather than display strings: branch, local upstream
ref, configured remote and remote ref, plus local and upstream commit IDs. Delayed writes stop
when any confirmed identity changes. Messages produced by remote transfer and checkout
commands are UI copy because the interface displays them verbatim.

`Repo.skip` is presentation text. Decisions use `Repo.skip_kind`, and publication surfaces use
`Repo.publish_eligibility`; neither parses a label. `Repo.remote_branch_tips` pairs each bounded
remote-tracking name with its local snapshot OID so a caller can form an absent/exact expectation.
That local observation never replaces the write path's authoritative `ls-remote` check.

## Placement checklist

When adding engine code:

1. Put process construction for Git in `git/command.rs`.
2. Choose the vertical feature that owns the capability before choosing `query`, `command`,
   or `model` within it.
3. Put stable cross-feature concepts in `domain/`, not a generic feature utility module.
4. Keep argv interpretation in `interfaces/cli/`; hand only a typed `Invocation` inward.
5. Keep cross-feature sequencing in `application/use_cases/` and generic scheduling in
   `application/execution/`.
6. Import concrete owner paths; do not add re-export barrels or compatibility modules.
7. Reuse `support::pool`, preserve exact identity guards, and preserve the batch safety floor.
8. Regenerate bindings after a wire change and keep generated engine contracts in their
   designated directory.
