# Adapters architecture

`gitdash-adapters` reaches processes, files, the network and the operating system. Each adapter
implements a port of `gitdash-client` and makes no product decision; a shell constructs it and
hands it to the client. Adapters import only `gitdash_client::ports`. The terminal adapter holds a
native CLI's place in the one-agent-per-repository rule only as the opaque `NativeCliSeat` its
port is handed (see the client's `ARCHITECTURE.md`).

| Tree | Ownership |
|---|---|
| `agents/` | Provider implementations, foreign-wire decoding, CLI runtime, credentials, and the final safety floor |
| `credentials/` | Obtaining a token — GitHub's OAuth device flow and the identity check every stored token passes — and reaching the engine-owned credential store over its stdin |
| `engine_sidecar/` | Engine process lifecycle and JSON stream framing. Where to look for the engine is passed in by the shell, including the development build directory |
| `terminal/` | PTY creation, shell selection, sessions, native CLI startup, and terminal adapter tests. A handle pairs the live session with a fresh attachment generation. Write, resize, detach and End check both under the registry lock. A queued replacement revokes the old attachment. Each repository has a mount number. Open and explicit recovery check it before touching a session, so a stale request cannot detach a newer session. Input is queued to a per-session writer thread, so the window never waits on a program that is not reading; past 1 MiB of unread input, further input is discarded and the terminal says so once per overflow |
| `watcher/` | Native file notification implementation and the path matching only it uses. A dropped-events notice from the OS re-probes every watched repository, as a watcher error does, and all repositories are registered in one committed batch |
| `repository_publishing/` | Hosted-repository provider implementations; typed mutation outcomes plus GitHub CLI creation and read-back verification |
| `working_file/` | The client's `WorkingFilePort`: handle-rooted regular UTF-8 reads; guarded atomic Unix saves with typed post-commit warnings; explicit read-only Windows capability |
| `storage/`, `external_open/` | Filesystem and launcher implementations. `storage/assistant_locks.rs` holds a repository across processes with a lock on `assistant-locks/<FNV-1a of the path>.lock` in the folder every GitDash program shares (`gitdash_core::shared_folder`, where the engine keeps its credential store), so both Mac apps see each other's locks; never inside the repository; the operating system frees it when its process dies, and the file itself is never deleted. On Windows, opening an editor or terminal never goes through `cmd.exe /C`: the VS Code shim is resolved to `Code.exe` when that file exists and is otherwise started as the program itself, Windows Terminal receives the directory with `;` escaped, and PowerShell is started in the directory instead of being given it as script text |
| `platform/` | Feature-independent process and filesystem policy used by adapters; it names no other adapter and no client type |

Provider-specific flags and defensive wire decoders stay beside each provider adapter. The
adapter safety floor remains the final gate immediately before spawning a provider process.

## Working-file containment

`working_file/` treats an opened repository directory as the authority boundary. It
opens the repository root, every descendant directory, and the final file without following
symbolic links or Windows reparse points, then performs reads through the fixed parent-directory
handle. A concurrent rename of the repository root or an ancestor therefore cannot redirect the
already opened capability.

On Unix, Save creates and synchronizes a same-directory temporary file through that parent handle,
preserves the original mode, rechecks the expected bytes, verifies that the temporary directory
entry still identifies the open file, and commits with a handle-relative rename. That rename is
the commit point. Parent-directory sync and read-back failures are typed post-commit warnings, not
retryable pre-commit failures. Portable filesystems still provide no cross-process lease for the
narrow identity-check-to-rename interval; the user-facing limitation documents that race.

On Windows, reads keep the same no-reparse capability, but snapshots declare Save unavailable and
the adapter rejects a direct Save before changing the filesystem. The metadata-preserving Windows
replacement API is path-based, so using it would weaken the handle-relative containment contract.
The client consumes this discriminated capability and the interface renders the buffer read-only
rather than allowing an edit that can only fail later.

## Placement checklist

1. Put a concrete implementation in `<technology-or-capability>/`, implementing a client port.
2. Put OS-only, feature-independent process policy in `platform/`.
3. Make an item public only when the shell constructs it.
