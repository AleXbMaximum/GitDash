import GitDashBinding
import ClientCache
import SwiftUI

/// What is looked through, the menus that change it, Rescan, search and settings.
struct HeaderBar: View {
    let cache: ClientCache
    let actions: WindowActions

    var body: some View {
        GlassEffectContainer(spacing: 8) {
            HStack(spacing: 8) {
                Icon(.folder, 14).foregroundStyle(Look.text2)
                if let catalog = cache.catalog {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Repositories \(cache.listing?.filter.total ?? catalog.found)")
                            .lineLimit(1)
                            .font(Look.font(13, .semibold))
                            .foregroundStyle(Look.text1)
                            .accessibilityIdentifier("shell.header.scope-title")
                        Text(catalog.scope.title)
                            .font(Look.mono(11))
                            .foregroundStyle(Look.text2)
                            .lineLimit(1)
                            .truncationMode(.head)
                            .help(catalog.scope.help)
                            .accessibilityIdentifier("shell.header.scope-path")
                    }
                    .frame(minWidth: 112, maxWidth: 220, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
                    if !catalog.notes.isEmpty {
                        Text(catalog.notes.split(separator: "\n").first.map(String.init) ?? "")
                            .font(Look.font(11))
                            .foregroundStyle(Look.text3)
                            .lineLimit(1)
                            .frame(minWidth: 64, maxWidth: 240, alignment: .leading)
                            .help(catalog.notes)
                            .accessibilityIdentifier("shell.header.scan-note")
                    }
                    FoldersMenu(cache: cache, catalog: catalog, actions: actions)
                    Button {
                        actions.send(.catalog(.rescan))
                    } label: {
                        Icon(.rotateCw, 13)
                            .rotationEffect(.degrees(catalog.scanning ? 360 : 0))
                            .animation(
                                catalog.scanning ? .linear(duration: 1).repeatForever(autoreverses: false) : .default,
                                value: catalog.scanning
                            )
                        Text(catalog.scanning ? "Scanning…" : "Rescan")
                    }
                    .buttonStyle(CommandButtonStyle(height: Look.controlHeightSmall, padding: 8, fill: true))
                    .frame(width: 96)
                    .disabled(!cache.idle)
                    .help(catalog.scope.rescanHelp)
                    .accessibilityIdentifier("shell.header.rescan")
                }
                Spacer(minLength: 8)
                if let listing = cache.listing {
                    SearchField(listing: listing, actions: actions)
                    SettingsMenu(cache: cache, actions: actions)
                }
            }
        }
        // Past the window's buttons, and never shorter than the title bar they stand in: neither
        // zooms.
        .padding(.leading, 78 / Zoom.shared.scale)
        .padding(.trailing, 12)
        .frame(height: 42 / min(1, Zoom.shared.scale))
        .band(.bottom)
        .contentShape(Rectangle())
        .gesture(WindowDragGesture())
    }
}

/// The search field. Typing waits a moment before it is sent, so the list is filtered once per
/// pause rather than once per key.
struct SearchField: View {
    let listing: ListingView
    let actions: WindowActions
    @State private var text = ""
    @State private var sending: Task<Void, Never>?
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 5) {
            Icon(.search, 12).foregroundStyle(Look.text2)
            TextField(text: $text, prompt: Text(listing.filter.searchPrompt).foregroundStyle(Look.text3)) {
                Text(listing.filter.searchHelp)
            }
            .textFieldStyle(.plain)
            .font(Look.font(12))
            .foregroundStyle(Look.text1)
            .focused($focused)
            .help(listing.filter.searchHelp)
            .accessibilityIdentifier("shell.header.search")
            .onExitCommand { if !text.isEmpty { text = "" } }
            if !text.isEmpty {
                Button {
                    text = ""
                } label: {
                    Icon(.circleX, 12)
                }
                .buttonStyle(IconButtonStyle(side: 22, radius: Look.radiusXS))
                .help("Clear search")
                .accessibilityLabel("Clear search")
                .accessibilityIdentifier("shell.header.search-clear")
            }
        }
        .padding(.vertical, 3)
        .padding(.horizontal, 9)
        .frame(width: 240, height: 26)
        .glassEffect(.regular.interactive(), in: Capsule())
        .overlay {
            if focused {
                Capsule().strokeBorder(Look.accent.opacity(0.75), lineWidth: 1)
            }
        }
        .contentShape(Capsule())
        .onTapGesture { focused = true }
        .onAppear { text = listing.search }
        .onChange(of: listing.search) { _, sent in
            if sending == nil, sent != text { text = sent }
        }
        .onChange(of: text) { _, typed in
            sending?.cancel()
            guard typed != listing.search else { return }
            sending = Task {
                try? await Task.sleep(for: .milliseconds(120))
                guard !Task.isCancelled else { return }
                actions.send(.filter(.setSearch(text: typed)))
                sending = nil
            }
        }
        .onChange(of: actions.findRequests) { focused = true }
    }
}

struct FoldersMenu: View {
    let cache: ClientCache
    let catalog: CatalogView
    let actions: WindowActions

    var body: some View {
        Menu {
            Button("Add Folder…") { actions.chooseFolder() }
                .disabled(!cache.idle)
                .accessibilityIdentifier("shell.folders.add-folder")
            if !catalog.scope.folders.isEmpty {
                Section("Looking in") {
                    ForEach(catalog.scope.folders, id: \.path) { folder in
                        Button(folder.name) { actions.send(.catalog(.removeFolder(path: folder.path))) }
                            .help(folder.removeHelp)
                    }
                }
                .accessibilityIdentifier("shell.folders.looking-in")
            }
            Divider()
            Button("New Workspace…") { actions.send(.workspaces(.newWorkspace(group: nil))) }
                .disabled(!cache.idle)
                .accessibilityIdentifier("shell.folders.new-workspace")
            Divider()
            Button("Export Repository List…") { actions.chooseExportTarget(workspaceGeneration: nil) }
                .disabled(!cache.idle || catalog.found == 0)
                .accessibilityIdentifier("shell.folders.export-list")
            if let workspace = cache.listing?.workspaces?.chips.first(where: \.chosen), let listing = cache.listing {
                let targets = listing.targets
                Button("Export \(workspace.name) (\(targets.workspace.count))…") {
                    actions.chooseExportTarget(workspaceGeneration: listing.workspaceGeneration)
                }
                .disabled(!cache.idle || targets.workspace.isEmpty)
                .help(catalog.scope.exportWorkspaceHelp)
                .accessibilityIdentifier("shell.folders.export-workspace")
            }
            Button("Restore From List…") { actions.chooseRestoreList() }
                .disabled(!cache.idle)
                .accessibilityIdentifier("shell.folders.restore")
            Button("Clone a Repository…") { actions.send(.transfer(.askClone)) }
                .disabled(!cache.idle)
                .accessibilityIdentifier("shell.folders.clone")
            if let menu = cache.publishProject?.menu {
                Button("Publish Local Project…") { actions.send(.publishing(.openPublishProject(path: nil))) }
                    .disabled(!cache.idle || !menu.available)
                    .help(menu.help)
                    .accessibilityIdentifier("shell.folders.publish-project")
            }
            Divider()
            Button("Show Git Output") { actions.send(.gitLog(.showGitLog)) }
                .accessibilityIdentifier("shell.folders.git-output")
            Button(catalog.scope.runLogTitle) { actions.send(.gitLog(.openRunLog)) }
                .help(catalog.scope.runLogHelp)
                .accessibilityIdentifier("shell.folders.run-log")
        } label: {
            Icon(.ellipsis, 15)
        }
        .menuStyle(.button)
        .buttonStyle(IconButtonStyle(side: 26, glass: true))
        .menuIndicator(.hidden)
        .fixedSize()
        .help(catalog.scope.menuHelp)
        .accessibilityLabel("Folders")
        .accessibilityIdentifier("shell.header.folders-menu")
    }
}

struct SettingsMenu: View {
    let cache: ClientCache
    let actions: WindowActions

    var body: some View {
        Menu {
            if let checks = cache.remoteChecks?.settings {
                Menu(checks.intervalLabel) {
                    Group {
                        ForEach(checks.intervals, id: \.seconds) { choice in
                            Toggle(choice.title, isOn: Binding(
                                get: { choice.chosen },
                                set: { _ in actions.send(.remoteSync(.setCheckInterval(seconds: choice.seconds))) }
                            ))
                        }
                    }
                    .accessibilityIdentifier("shell.settings.check-interval")
                }
                .accessibilityIdentifier("shell.settings.check-remotes")
                Menu(checks.findLabel) {
                    ForEach(checks.finds, id: \.pull) { choice in
                        Toggle(choice.title, isOn: Binding(
                            get: { choice.chosen },
                            set: { _ in actions.send(.remoteSync(.setAutoPull(on: choice.pull))) }
                        ))
                        .accessibilityIdentifier(
                            choice.pull ? "shell.settings.auto-pull-pull" : "shell.settings.auto-pull-fetch"
                        )
                    }
                }
                .accessibilityIdentifier("shell.settings.auto-pull-mode")
                Divider()
            }
            if let catalog = cache.catalog {
                Toggle(catalog.scope.watchTitle, isOn: Binding(
                    get: { catalog.watching },
                    set: { actions.send(.catalog(.watchLocalChanges(on: $0))) }
                ))
                .help(catalog.scope.watchHelp)
                .accessibilityIdentifier("shell.settings.watch-local")
            }
            if let shortcut = cache.window?.shortcut {
                Toggle("Summon with \(shortcut.keys)", isOn: Binding(
                    get: { shortcut.on },
                    set: { actions.send(.window(.setGlobalShortcut(on: $0))) }
                ))
                .accessibilityIdentifier("shell.settings.global-hotkey")
                if let error = shortcut.error {
                    Text(error).accessibilityIdentifier("shell.settings.hotkey-error")
                }
            }
            if let listing = cache.listing {
                Divider()
                Menu(listing.filter.density.title) {
                    ForEach(listing.filter.density.choices, id: \.id) { choice in
                        Toggle(choice.title, isOn: Binding(
                            get: { choice.chosen },
                            set: { _ in actions.send(.filter(.setDensity(density: choice.id))) }
                        ))
                        .help(choice.help ?? "")
                        .accessibilityIdentifier(choice.id == .standard
                            ? "shell.settings.density-standard" : "shell.settings.density-compact")
                    }
                }
                .accessibilityIdentifier("shell.settings.list-density")
            }
        } label: {
            Icon(.settings, 15)
        }
        .menuStyle(.button)
        .buttonStyle(IconButtonStyle(side: 26, on: cache.remoteChecks?.settings.on == true, glass: true))
        .help([cache.catalog?.scope.watchHelp, cache.remoteChecks?.settings.help].compactMap { $0 }.joined(separator: "\n"))
        .menuIndicator(.hidden)
        .fixedSize()
        .accessibilityLabel("Settings")
        .accessibilityIdentifier("shell.header.settings-menu")
    }
}
