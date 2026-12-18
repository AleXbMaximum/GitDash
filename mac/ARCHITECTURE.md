# The SwiftUI app (`mac/`)

GitDash on macOS, in SwiftUI, over the same Rust client as the Tauri app, and named GitDash like it. It draws what the client sends and sends
back what the user did; it decides nothing and writes no sentence of its own.

```text
mac/
├── bridge/        Rust crate: the UniFFI surface of `shared/client`, and the adapters it starts with
├── Client/        Swift package: the generated binding and the main-actor cache
│   ├── Generated/            C headers for the Rust library (from `npm run bindings`)
│   ├── Sources/Binding/      generated Swift, module `GitDashBinding`; never edited by hand
│   ├── Sources/ClientCache/  the cache, the patch inbox, the connection, dialog answering
│   └── Tests/                tests over fixtures a real client recorded (`mac/bridge/tests`)
├── App/           life of the app: window, menu bar, global shortcut, platform effects
├── Features/      one folder per capability, as in `shared/client`
├── Shared/        view helpers with no capability: the look, hover cards, table cells
│   ├── Look.swift            colours, type, sizes and controls of the shared look
│   └── Icons.xcassets/       the other interface's icons (from `scripts/icons.mjs`)
├── Config/        xcconfig files
├── project.yml    XcodeGen spec; the generated project is ignored by Git
└── scripts/        build.sh; icons.mjs
```

## Flow

The client runs on its own thread and sends `Patch`es and `PlatformEffect`s. `ClientInbox` moves them to
the main queue in bursts, keeping each effect after the patches sent before it. `ClientCache` applies
them: one `RepositoryModel` per path, so a patch to one row redraws that row, and a `structure` counter
that goes up only when the list's shape changes, which is when the table reloads. Views read the cache and
send intents through `WindowActions`; only `Client/` calls the binding's functions and client object.
A Details view acts on its repository through `WindowActions.inDetails(drawnFrom:)`, which binds the
act to the opening it was drawn from, so a late press never lands on the next repository.

Large state in the cache changes in part: the transcript grows by difference (`Transcript`), previews
and agent marks change by path, and the file text by revision.

A successful `terminalOpen` returns the attachment handle used for input, resizing, detach and
End. SwiftTerm receives bytes directly on the reader thread. Input stays disabled until open
succeeds. Retry and Reconnect send the displayed repository and mount number to Rust.
A native retry repeats the permission question. Reconnect asks Rust to restore the retained
session or a shell.

AppKit can deliver folders before the window is ready. `OpenFolders` buffers these URLs for
one batch on connection. Closing hides the window. Ordinary quit returns `terminateLater` and
replies once the shared client decides. `applicationWillTerminate` handles final cleanup.

## Rules the checker holds (`tools/architecture/check.mjs`)

- No string literal of more than three words in `App`, `Features` or `Shared`: sentences come from
  `shared/rules`.
- No `default` case in a switch over a generated enum, so a new case stops the build.
- Only `Client/` reaches Rust.
- Neither interface names the other.
- Every surface in `shared/client/surfaces.json` is drawn, through a checked
  accessibility identifier, keyboard handler or menu mapping, or marked for the Mac `pending` (not drawn, and then not named) or `disabled`
  (drawn, unusable for the reason it gives), each with a reason. `npm run vite:build` and a release
  `xcode` step run the check with `--release`, which refuses while anything is pending.

## Look

The app is dark-mode only and pairs the exact original layout geometry with native macOS
27.3 Liquid Glass (`WindowGlassBackdrop` behind-window vibrancy, `glassEffect`,
`GlassEffectContainer`, `.buttonStyle(.glass)` / `.glassProminent`, `scrollEdgeEffectStyle`).
`Shared/Look.swift` holds the dark and increased-contrast dark palette, type sizes, radii, and
shared Liquid Glass controls (`CommandButtonStyle`, `IconButtonStyle`, `FilterChipStyle`,
`ChipButtonStyle`, `Segmented`, `PaneTitle`, `Placeholder`, `Pill`). The app locks `NSApp.appearance`
and `MainWindow` to `.darkAqua` and applies `.preferredColorScheme(.dark)` across the window,
sheets and popovers.

The main window and Details sheet each host one `WindowGlassBackdrop` outside the zoomed
content. It dims the native behind-window HUD material once. Keep the large scroll views
and tables clear so the same blurred background shows through their rows. Reduce Transparency
and Increase Contrast switch the backdrop to solid graphite.

The icons are the other interface's lucide icons. `node mac/scripts/icons.mjs` finds every icon that
`app/src` imports and writes each as a template vector into `Shared/Icons.xcassets`, so adding an icon
there, running the script and adding its case to `Glyph` makes it `Icon(.name, size)` here.

## Dialogs

`DialogSheet` draws prompts and confirmations. Return and a countdown press only the first action that is
not dangerous, and none when the actions are peers (`Confirmation.defaultChoice`). One answer goes out per
number and attempt (`DialogAnswers`): the client asks again under a new attempt when an answer came too
early. `HeldCountdown` counts only while its sheet is on top of the active app; any key, click or scroll,
and the moment the sheet stops being key, the app stops being active or the screen goes dark, holds it
for good (`CountdownRun`).

## Zoom

View > Zoom In, Zoom Out and Actual Size scale the whole interface in steps of 10% and let the layout
reflow (`Shared/Zoom.swift`). `zoomed()` goes at the root of the window, of every sheet and of every
popover, since each is a window of its own. The window's smallest and largest sizes follow the zoom, and
Zoom In stops where the narrowest layout would no longer fit the screen.

A table of SwiftUI rows needs care. SwiftUI scales a hosted table by its coordinates, and the hosting
views inside it do not follow: their buttons answer, and are announced, where they would stand at actual
size. So `HostingCell` undoes the scale and zooms its own content, and a SwiftUI `List` is `unzoomed()`
with each row `zoomed()`. Check a new table at 130% with real clicks (`zoom:3;click:x,y` in a script):
a picture looks right either way.

## Building

`mac/scripts/build.sh` holds every step, and `./builder.command build native` runs them in order:

```text
engine                  the release engine, copied into the bundle as gitdash-engine
ffi [debug|release]     the Rust library (profile dev or native-release) packed as an xcframework
project                 the Xcode project
xcode [debug|release]   the app bundle, unsigned
sign [debug|release]    the engine, then the app around it
```

`app` runs all of them, and `test` runs the Swift tests. The Swift binding and the fixtures are committed
and come from `npm run bindings`, which no build runs: a binding behind the Rust library stops the Swift
tests at their first call, and stale fixtures fail `cargo test --workspace`. Signing uses
`GITDASH_SIGN_IDENTITY` when set (`-` signs ad hoc), else the one code-signing identity in the keychain.

Xcode's output goes to `mac/.generated/DerivedData` and the Swift package checkouts to
`mac/.generated/SourcePackages`; `GITDASH_DERIVED_DATA` and `GITDASH_SOURCE_PACKAGES` move them, and
`build native` uses its own pair under `mac/.generated/builder/`. Keep the checkouts out of the derived
data: each is a Git repository, and the Builder's cleanup refuses to delete a folder that holds one.

Debug builds read their data folder and starting folder from `GITDASH_NATIVE_DATA` and
`GITDASH_NATIVE_FOLDER`, never the user's own; `GITDASH_NATIVE_WIDTH` sets the window width for
screenshots, and `GITDASH_NATIVE_SCRIPT` runs the steps listed in
`App/ScriptedSession.swift` through the same intents as a click. Start such a build by running the executable inside the
bundle: launched through Launch Services, its first read of an external volume waits for a consent the
terminal already holds. A release build is GitDash on the Mac: it has the Tauri app's identifier
(`io.github.alexbmaximum.GitDash`) and keeps its data in the same Application Support folder, so it
replaces that app in place. `builder.command app-self` builds it and installs it in /Applications.
