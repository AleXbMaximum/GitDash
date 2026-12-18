# GitDash interface architecture

`app/src/` is the React interface runtime. Its tree is organized by semantic ownership:
a file first belongs to an application layer, then to the page, widget, feature, entity, or
adapter that owns its behavior. Directory depth is useful only when it identifies a real owner.

## Dependency direction

Production imports flow down this graph:

```text
app -> pages -> widgets -> features -> entities -> client/generated
 |       |          |          |
 |       |          |          +--------> client
 +--------------------------------------> client

pages, widgets, entities -> client/generated only
app, pages, widgets, features, entities, client -> shared
client -> entities
shared -> shared
```

The arrows describe permission, not an obligation to skip owners. A page composes its widgets;
a widget composes related features; a feature owns one user capability. Lower layers never import
the composition above them. Pages, widgets, and features also do not import sibling owners. Their
nearest common parent coordinates them through narrow controller or runtime ports.

What GitDash remembers and decides about repositories is not here. The Rust client
([`shared/client`](../../shared/client/ARCHITECTURE.md)) holds the repository list, the selection,
workspaces, the open Details session, the open dialog and the running operation. This tree draws them
and sends back what the user did.

GitDash has one native window and therefore one page owner:
`pages/repository-dashboard/`. Overlays are regions of that page, not independent pages. Create a
second page only when the product gains a separately routable whole-window surface.

## Ownership tree

```text
app/src
├── app
│   ├── bootstrap                 React mount and root controller projection
│   ├── composition               object graph, persistence, and one invalidation signal
│   ├── lifecycle                 window-wide lifecycle capabilities
│   ├── orchestration
│   │   ├── dialogs               content of the dialogs TypeScript still keeps, by the client's number
│   │   └── repository-operations common mutation runtime, and the client as the features' ports see it
│   └── styles                    product-wide visual foundation
├── pages
│   └── repository-dashboard      the complete GitDash window and overlay routing
├── widgets
│   ├── repository-list           list and cards, filter and workspace bars, and batch actions
│   └── repository-detail         the Details sheet, its panes, and dock
├── features
│   ├── repository-publishing     the Publish local project wizard, drawn from Rust's view
│   ├── repository-trust          confirming git's directory-ownership exception
│   ├── credentials               the sign-in dialog, drawn from Rust's view
│   ├── remote-sync               how a fetched Push or Sync plan is drawn
│   ├── working-tree              the change list, commit box, discard dialogs and row diff previews, drawn from Rust's views
│   ├── file-editor               the open file's editor and the draft typed ahead of Rust's copy
│   ├── history                   the graph Rust draws, explicit history mutations, and stopped-operation recovery
│   ├── stashes                   the stash pane, drawn from the client's view
│   ├── worktrees                 the work-tree pane, drawn from the client's view
│   ├── terminal                  the xterm view of a session the Rust client names
│   ├── git-log                   the Git output pane and its tracing switch
│   └── agent-chat
│       ├── model                  what is typed and not yet sent
│       └── ui                     the Agent tab and provider settings the Rust client describes
├── entities
│   ├── client                    ClientView: what is seen of the Rust client, and `send`
│   ├── repository                how a count or a sha is written, and repository presentation
│   ├── operation                 the engine record and controller contracts
│   ├── change                    diff and path-tree presentation
│   └── history                   the short form of a sha, until the history dialogs are Rust's
├── client                      the one way to Rust and to the shell around this page
│   ├── doors.ts                  the Rust client's two commands: attach and send
│   ├── ClientMirror.ts           this page's copy of the Rust client's state
│   ├── terminal.ts               the embedded terminal's byte stream
│   ├── host                      the shell's own window, desktop, clipboard and dialog calls
│   └── generated
│       ├── engine                Rust engine DTOs
│       └── host                  Tauri command and event DTOs
├── shared
│   ├── lib                       business-free helpers
│   ├── platform                  business-free capability interfaces
│   └── ui                        reusable interaction primitives
└── test-support                  cross-owner test fixtures and harnesses only
```

Tests live beside the production owner they verify. `test-support/` may support tests across the
tree, but production files must never import it.

## Stateful owners

The application exposes one `useSyncExternalStore` signal so sequential asynchronous workflows
can remain ordinary controller code. That signal does not make `ApplicationStore` the behavior
owner. `app/composition/ApplicationStore.ts` may construct controllers, connect their narrow
ports, restore and persist their settings, and start application lifecycle listeners. Concrete
feature state and feature workflows remain in their feature or widget owner.

Only genuine object-graph files belong in `app/composition/`. It is not a destination for a
generic coordinator, manager, facade, or compatibility proxy. Application-wide orchestration
with its own invariant belongs under a named `app/orchestration/<invariant>/` owner.

The current stateful branches are:

- `ClientMirror` holds this page's copy of the Rust client and implements `ClientView`. Pages, widgets
  and features take `ClientView`; only `app` and `client` know the mirror. The List row and
  Card shells draw the same `Row` and `ListingView`, so changing layout cannot fork repository
  behavior. A group's identity is its `id` and `kind`; its title is display data.
- `ClientFollower` runs the steps the window takes when the client's copy changes: the badge
  count and the global shortcut.
- Staging, committing, discarding, the change list, row diff previews and the open file's buffer are
  the Rust client's. The interface draws `ClientView.workingTree`, `openChanges`, `diffPreview(path)`
  and `fileEditor`, and keeps two drafts: the commit message (`CommitDraft`) and the text typed
  into the editor since Rust last replaced it (`FileDraft`), which it sends on every change.
  Which folders of the change list are folded is the page's.
- The history actions are the Rust client's. The graph opens a menu by naming its commit or ref, draws
  the items `ClientView.history.menu` carries and names the one chosen; a copy and the archive's
  save dialog stay the page's. The stopped-operation banner draws `history.recovery`.
- Signing in and publishing a project are the Rust client's. The interface draws
  `ClientView.signIn` above the dialog slot and `ClientView.publishProject` in it, and keeps only
  the text being typed. A pasted token is sent once and cleared.
- `AgentProviderCoordinator` owns provider configuration and capabilities.
  `AgentConversationCoordinator` owns threads and turn lifecycle. Conversation receives the
  provider operations it needs through a narrow port; the two concrete sub-owners do not import
  one another. `AgentControllers` is a UI composition shape, not a behavior facade.

Runtime ports make ownership explicit; they must not conceal a sibling dependency or a runtime
cycle. If two leaves repeatedly call each other, move the shared invariant to their nearest common
parent instead of weakening the import graph.

## Repository operation authority

Only one operation may change repositories at a time. The Rust client enforces that;
`app/orchestration/repository-operations/` is the one way to it for the features here.

- `RepositoryOperationRuntime` shows what runs and what the last run left, as the Rust client tells
  it. No feature here takes a lease or runs a write any more: each sends an intent.
- A checkout is one intent. The Rust client holds its lease until the list and an open Details have
  been read again, for the list and the graph alike.
- `client/ClientMirror.ts` is this page's read-only copy of what the Rust client
  knows. Nothing here decides from it whether an operation is safe. Only `client` and `app`
  call the client's commands (`client/doors.ts`).

This common parent prevents a UI surface from bypassing the mutation gate.

## Keyboard command ownership

WebView key events resolve to the generated `WindowCommand` contract. `shared/ui/command-scope/`
routes each semantic command to the frontmost owning surface; dialogs and menus block lower
scopes, while a focused editor claims only the commands it implements. Feature code must not
recreate command-token strings or bypass this scope stack with a second document-level
interpretation of the same accelerator.

The repository-list widget owns focus movement within its items: List uses Up/Down, Cards use
four-arrow spatial navigation, and both use Home/End for the first or last item, Space for
checkbox-equivalent selection, Enter for Details, and the context-menu command for repository
actions.

## Effects, contracts, and presentation

Tauri APIs and plugins are adapters. Direct `@tauri-apps/*` imports are limited to `client/`.
Features may call a `client/host` adapter, but pages, widgets, entities and shared code remain
effect-free. No engine argument is written anywhere in `app/src`: only the Rust client starts the
engine. Fixed wire shapes come from
`client/generated/`; regenerate them with `npm run bindings` and never edit them by hand.

The generated Rust `DesktopEnvironment` is the only runtime-platform authority. This interface
ships only on Windows: bootstrap maps the reported platform to `windows` or `other` (an
unsupported host, a test, or before the host answers), records that as `data-platform` and keeps
the independent `visualLanguage` value `ios27`; production code must not inspect browser
navigator identity fields or recreate the retired `data-os` split. Runtime identity owns
shortcuts, terminology, native-shell behavior, and platform accessibility policy. It does not
choose the visual language.

CSS follows its presentation owner. `foundation.css` provides platform-neutral safe defaults and
`ios27-portable.css` is the complete iOS 27-inspired visual contract for every host. Page, widget,
feature, entity, and shared-primitive styles follow those two files. The final delta file is
`platform-windows.css`; OS-specific selectors are legal only there. The Windows delta may provide
a Windows-native compatibility fallback, but no other stylesheet may consume Windows fonts,
terms, tokens, assets, or selectors. Portable controls use opaque materials and explicit borders
or fills. Simulated native glass, ambient
material gradients, elevation shadows on persistent controls, and lift or scale interaction
transforms are forbidden; only the native host may claim an operating-system-owned surface.
`app/bootstrap/main.tsx` owns and preserves this cascade:

```text
foundation -> ios27-portable -> owner CSS -> platform-windows
```

An entity presentation primitive keeps its CSS beside its entity UI, while business-free reusable
primitive CSS lives in `shared/ui/`. Inline styles are reserved for values computed at runtime.

Imports name their concrete source file. `index.ts` barrels, aggregation re-exports, facade
modules, and compatibility proxies are forbidden because they erase the ownership path and can
hide cycles.

## Placement checklist

Before adding or moving code, answer these questions in order:

Two questions come first. Can it be answered from given values, or is it a sentence? It goes in
`shared/rules`. Must it be remembered about repositories or about what is open? It goes in
`shared/client`. Only then:

1. Does it mount the app, wire owners, persist the whole graph, or own a window-wide lifecycle?
   Place it in the matching `app/` child; otherwise continue downward.
2. Is it a complete routable window surface? It is a page. A dialog or pane is not a page.
3. Does it compose several features into one reusable screen region? It is a widget.
4. Does it implement one user-visible capability with its own state or workflow? It is a feature.
5. Is it a pure business decision or presentation-independent controller contract? It is an
   entity.
6. Does it call the Rust client, the Tauri host or the terminal? It belongs in `client/`.
7. Is it a generated wire shape? It belongs under `client/generated/<producer>/`.
8. Is it genuinely business-free and reusable across unrelated owners? Only then is it shared.
9. Would the change create a sibling import or a cycle hidden behind callbacks? Move the shared
   invariant to the nearest common parent and inject narrow ports downward.
10. Can the new file be imported directly? If yes, do not add an index, re-export, or facade.

Run `npm run check` from `app/` after structural changes. The architecture checker verifies owner
roots, dependency direction, sibling isolation, cycles, the single-page tree, composition
placement, generated banners, opaque operation authority, and Tauri boundaries.
