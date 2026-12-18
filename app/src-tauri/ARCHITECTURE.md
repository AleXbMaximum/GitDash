# Native host architecture

The Tauri host, GitDash on Windows, connects the WebView to `gitdash-client` and to the operating system. The use
cases and ports live in [`shared/client`](../../shared/client/ARCHITECTURE.md) and the
implementations in [`shared/adapters`](../../shared/adapters/ARCHITECTURE.md); this crate keeps only
what needs Tauri:

```text
bootstrap
├──> ipc ─────────────> gitdash-client
├──> adapters/tauri ──> gitdash-client ports
└──> gitdash-adapters
```

`bootstrap/` is the only composition root. It constructs concrete adapters, passes in what they
cannot know from their own location (the config and resource folders, and the engine's
development build directory), installs them as Tauri state, mounts IPC commands, and wires window
lifecycle events. Main-window close and exit requests keep the WebView alive until the
shared client replies on a host-owned channel. A one-shot approval resumes exit on the main
thread. Final exit stops the client, flushes settings and closes the terminals. A capability with a real use case is injected into its client service and that
service is installed; a capability whose service would only forward is installed as its port
directly. Tauri pairs `manage` with `state` by type at runtime, so each such port declares one
`Shared*` alias beside itself and both sides use it; spelling `Arc<dyn Port>` at the two ends
separately invites a mismatch the compiler cannot see.

## Owners

| Tree | Ownership |
|---|---|
| `bootstrap/` | Composition: plugins, adapters, client services, Tauri state, run events |
| `ipc/commands/` | Thin Tauri input/output translation for the generated command surface |
| `ipc/page.rs` | Where the client's patches and effects go: the page that is open now. Effects from before the first page wait for it |
| `adapters/tauri/` | Event, window, and badge implementations of client ports |

IPC may use Tauri transport types but names no concrete adapter; only `bootstrap/` names
`gitdash-adapters`. `adapters/tauri/` keeps its name: a crate-root `tauri` module would shadow the
`tauri` crate in every path.

## Contracts

Rust owns the Tauri command signatures, assistant event and capability types, engine output, and
everything the client sends: its views, its effects, and the intents it takes. Running
`npm run bindings` from `app/` generates `app/src/client/generated/host/commands.ts`.

The client reaches the page through two channels that the page hands over in `client_attach`. A page
that reloads attaches again and receives everything once more. The page sends what the user asked for
through `client_send`, which returns at once; the other `client.rs` commands are the bridge for rules
that are still TypeScript.

`DesktopEnvironment` reports the Rust compile-target platform and remains a client contract
(`ports/desktop.rs`) without a Tauri dependency. Thin IPC exposes it to bootstrap; the interface
does not infer an OS from WebView browser text. This value selects platform semantics and native adapters, not visual
language. Native window, taskbar, dialog, and accessibility behavior stays in the
matching Tauri adapter rather than leaking OS policy into shared code.

Public command and contract documentation belongs on the final Rust owner so regeneration does
not discard it. `lib.rs` exposes only the deliberate `ipc::export_bindings` binary seam; other
aggregation re-exports and compatibility modules are forbidden.

## Placement checklist

1. Put ports and services in `gitdash-client`, and implementations in `gitdash-adapters`; only an
   implementation that needs Tauri belongs in `adapters/tauri/`.
2. Translate only transport concerns in `ipc/commands/`.
3. Assemble new services and adapters in `bootstrap/`, binding a directly-managed port
   through the `Shared*` alias its port module declares.
4. Regenerate host contracts after changing a command, event, or fixed wire type.
