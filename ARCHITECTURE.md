# GitDash architecture

GitDash is one product with three runtime owners. The source tree follows those runtime
boundaries first and semantic ownership inside each runtime second:

```text
GitDash
├── core/              standalone Rust engine and CLI, plus a library of its request and record types
├── shared/rules/      what GitDash decides and says, as pure functions
├── shared/client/     what the desktop apps remember and coordinate, behind ports
├── shared/adapters/   processes, files, network and OS reached for the client
├── app/src/           React interface of GitDash on Windows
├── app/src-tauri/     Tauri shell on Windows: composition, IPC, and Tauri-only adapters
├── mac/               GitDash on macOS (SwiftUI), and `mac/bridge`, its way into `shared/client`
└── tools/             project tooling and architecture checks
```

`shared/*`, `app/src-tauri` and `mac/bridge` form the root Cargo workspace with one lock file.
`mac/bridge` is not a default member: building it turns on the `uniffi` feature of `shared/rules` and
`shared/client`, which no Windows build compiles. `core/` stays outside the workspace, with its own
lock and no dependencies. Cargo output stays in `app/src-tauri/target` and
`core/target`. `build native` puts Xcode's in `mac/.generated/builder/DerivedData`, a build
cleanup target, and the Swift package checkouts beside it in `SourcePackages`, which cleanup
preserves because each checkout is a Git repository.

The surface ledger in `shared/client/surfaces.json` names each desktop control. The architecture
check follows Swift identifier arguments, menu and keyboard bindings, and named helper mappings.
For Windows it checks the TypeScript syntax or Rust model listed in
`tools/architecture/windows-surfaces.json`. Shared renderers can supply several entries.
These checks detect missing bindings. Runtime behavior needs interaction tests. Release builds
refuse pending entries on either desktop.

The folders above are deployable or executable boundaries, not arbitrary containers. Adding a
`Dev/` wrapper would add depth without adding ownership, so product code remains under these
explicit roots.

## Shared rules

Every production file has one semantic owner. Its path must answer, in order:

1. Which runtime executes it?
2. Which page, capability, or domain owns it?
3. Is it a model, use case, interface, adapter, or presentation detail?
4. Which higher layer is allowed to depend on it?

Cross-capability invariants belong to the nearest common parent. A leaf capability must not own
state that another leaf also has to mutate. Generated contracts live under an explicit
`client/generated/` owner and are never edited by hand.

Imports are explicit. TypeScript `index.ts` barrels and Rust wildcard or aggregation re-exports
are not used to conceal ownership. Small boundary files are valid; large cohesive parsers,
safety gates, and process lifecycles are not split merely to satisfy a line-count target.

## Interface

See [`app/src/ARCHITECTURE.md`](app/src/ARCHITECTURE.md) for the complete interface owner tree,
stateful boundaries, and placement checklist.

The React tree is ordered by composition depth:

```text
app
└──> pages
     └──> widgets
          └──> features
               ├──> entities ──────> client/generated
               └──> client
all interface layers ───────────────> shared
```

- `app` owns bootstrap, lifecycle, and composition.
- `pages` own complete window surfaces and overlay routing.
- `widgets` compose several features into repository-list and repository-detail regions.
- `features` own user-visible capabilities and their scoped controllers.
- `entities` own `ClientView`, through which everything above sees the Rust client, and the pure
  decisions that have not moved to `shared/rules` yet.
- `client` is the one way to Rust and the shell: the Rust client's `attach` and `send`, this page's
  copy of its state, the terminal stream, the window's own calls, and the generated contracts.
- `shared` knows no GitDash business type.

The Rust client decides what is listed, what is selected, which repository and dialog are open, and
what a batch touches. The interface draws from its read-only copy and answers with intents.

The interface retains one mutable application-store signal so sequential asynchronous workflows
remain readable. The root store composes scoped capability controllers; feature UI receives only
the controller surface it needs and does not depend on the whole application store.

## Presentation direction

Both apps use one iOS 27-inspired visual language: the React interface on Windows, and the SwiftUI
app on macOS drawn to the same geometry (`mac/ARCHITECTURE.md`). The Tauri host reports its
compile-target platform through the generated `DesktopEnvironment` contract; the interface must not
infer it from browser text.

```text
iOS 27 visual contract -> shared React/CSS -> Windows delta
Rust host platform    -> generated IPC -> runtime identity -> native adapters
```

Direction is one-way. The portable iOS 27 presentation is complete before the Windows delta is
applied. Its in-window controls are semantic WebView controls with opaque, flat materials; they do
not imitate WinUI with backdrop blur, glass gradients, raised-button shadows, or lift and press
transforms. When behavior genuinely belongs to the operating system, the Tauri adapter owns it;
engine behavior, application state, and Git safety workflows remain shared.

## Native host

The native host uses ports and adapters across four crates, so the compiler enforces the
direction:

```text
app/src-tauri (bootstrap, ipc, adapters/tauri)
├──> shared/adapters ──> shared/client ports
└──> shared/client: api ──> features, window ──> operations ──> engine ──> store ──> ports
                                └──> shared/rules <───┘
```

IPC commands translate generated Tauri inputs and outputs only. `gitdash-client` owns use cases
and ports without depending on Tauri, HTTP, notify, or pseudo-terminal libraries, and starts no
process, file access or network call. It keeps the repository list, the Details session, the open
dialog, the operation lock, the receipts, the engine log and the settings on one thread, and sends each shell the changes to a read-only copy of them.
`gitdash-rules` holds the decisions and the sentences, and can do nothing but answer.
`gitdash-adapters` implements those ports, with
feature-independent process and operating-system policy in its `platform/`. Only `bootstrap/`
names a concrete adapter. See [`shared/rules`](shared/rules/ARCHITECTURE.md),
[`shared/client`](shared/client/ARCHITECTURE.md),
[`shared/adapters`](shared/adapters/ARCHITECTURE.md) and
[`app/src-tauri`](app/src-tauri/ARCHITECTURE.md).

Agent-pane turns and interactive native CLIs share one repository occupancy invariant. It lives
in the client's `agent_chat` feature; the terminal adapter only carries the opaque seat its port
is handed with a native CLI, and lets go of it when the process ends.

## Engine

The engine keeps `support/` and `git/` as its stable foundation. Higher code flows downward:

```text
main ─────────────> lib (run)
lib ──────────────> interfaces/cli + application + git + support
interfaces/cli ──> application/request + feature request models + domain + support
application ─────> features + domain + support
features ────────> domain + git + support
domain ─────────> support
git, support ───> standard library
contract ───────> domain + feature query DTOs
```

`main.rs` only calls `gitdash_core::run`. The library keeps every module private and re-exports
one named list: the typed request and its parser, and the records the engine writes as JSON. An
optional `wire` feature gives those records serde with the engine's exact JSON spelling.

CLI parsing produces a typed application invocation. Application code does not depend on CLI
types or call Git directly. Features group complete product capabilities, with `query`,
`command`, `model`, and `policy` children where needed. Sibling features do not import one
another; application use cases compose them. Queries never depend on commands. Only `git/`
starts Git in production, and only command paths may change repository state.

The external CLI flags, JSON shapes, generated TypeScript names, user-visible operation messages,
remote identity guards, family-aware scheduling, fast-forward-only batch floor, and no-force-push
policy are compatibility and safety contracts during structural changes.

## Enforcement

Architecture is verified together with formatting, generated contracts, type checking, and tests.
The checker rejects forbidden layer edges, cycles, barrels, missing generated-file banners, framework
leaks into application code, browser-derived platform identity, reversed platform presentation,
and production Git process creation outside `git/`. For the Rust crates it also rejects client
code that reaches files, processes, the network or another crate outward or starts a thread outside
its store, client modules that skip a layer or run the engine past its gate, adapters that use the
client beyond its ports, a concrete adapter named outside `bootstrap/`, any `pub use`
other than the engine library's named list and the host's `export_bindings`, and an engine entry
call anywhere but `core/src/main.rs`.

Where a decision has moved to Rust, the checker keeps it there: TypeScript may not sort repositories,
pages, widgets and entities may not filter or search a list of them, only Rust asks the engine for a
scan or for Details, and no setting has a writer on both sides.

Rust paths are resolved to their absolute `crate::` form before those rules run, so a relative
`super::` chain cannot reach a layer the same rule forbids by its long name. A file the parent
declares as `#[cfg(test)] mod name;` is treated as test code, exactly as an inline test module is.

Two rules cover what the compiler cannot see. A file named `X{Controller,Controllers,Coordinator,
Runtime}.ts` must declare an exported `X`. A CSS class declared by one feature's stylesheet must
not be rendered by another feature — `app/styles`, `shared/ui`, an entity's presentation primitive
and a widget's own chrome are the shared vocabulary and are exempt.
