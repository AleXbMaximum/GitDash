import GitDashBinding
import ClientCache
import SwiftUI

struct WorkspaceBarView: View {
    let bar: WorkspaceBar
    let active: String
    let idle: Bool
    let actions: WindowActions

    var body: some View {
        GlassEffectContainer(spacing: 6) {
            HStack(spacing: 6) {
                Button { show("") } label: { label("All", count: bar.allCount, on: active.isEmpty) }
                    .buttonStyle(FilterChipStyle(on: active.isEmpty))
                    .fixedSize()
                    .help(bar.allHelp)
                    .accessibilityIdentifier("workspaces.bar.all")

                ForEach(bar.chips, id: \.id) { chip in
                    workspaceChip(chip)
                }

                Button {
                    actions.send(.workspaces(.newWorkspace(group: nil)))
                } label: {
                    Icon(.plus, 14)
                }
                .buttonStyle(IconButtonStyle())
                .help("Make another workspace")
                .accessibilityLabel("Make another workspace")
                .accessibilityIdentifier("workspaces.bar.new")
                Spacer()
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 3)
        .band(.bottom)
    }

    @ViewBuilder
    private func workspaceChip(_ chip: WorkspaceChip) -> some View {
        let content = HStack(spacing: 0) {
            Button { show(chip.id) } label: { label(chip.name, count: chip.count, on: chip.chosen) }
                .buttonStyle(FilterChipStyle(on: false, inGlass: chip.chosen))
                .help(chip.help)
                .accessibilityIdentifier("workspaces.bar.chip")
            if chip.chosen {
                Menu {
                    WorkspaceMenu(chip: chip, bar: bar, actions: actions)
                } label: {
                    Icon(.ellipsis, 13)
                }
                .menuStyle(.button)
                .buttonStyle(IconButtonStyle(side: 22, radius: 11))
                .menuIndicator(.hidden)
                .fixedSize()
                .help(chip.menuHelp)
                .accessibilityLabel(chip.menuHelp)
                .accessibilityIdentifier("workspaces.bar.chip-menu-trigger")
            }
        }
        .frame(minWidth: 96, maxWidth: 220, minHeight: 24, alignment: .leading)
        .fixedSize()
        .opacity(chip.dim ? 0.55 : 1)
        .contextMenu {
            WorkspaceMenu(chip: chip, bar: bar, actions: actions)
                .accessibilityIdentifier("workspaces.bar.chip-context")
        }

        if chip.chosen {
            content.glassEffect(.regular.interactive(), in: Capsule())
        } else {
            content
        }
    }

    private func label(_ name: String, count: UInt32, on: Bool) -> some View {
        HStack(spacing: 4) {
            Text(name).lineLimit(1).truncationMode(.tail)
            Text(count, format: .number)
                .font(Look.font(11))
                .monospacedDigit()
                .foregroundStyle(on ? Look.text1 : Look.text2)
                .frame(width: 28, alignment: .trailing)
        }
        .foregroundStyle(on ? Look.text1 : Look.text2)
    }

    private func show(_ id: String) {
        actions.send(.workspaces(.showWorkspace(id: id)))
    }
}

/// The same menu on right-click and behind the active chip's button.
struct WorkspaceMenu: View {
    let chip: WorkspaceChip
    let bar: WorkspaceBar
    let actions: WindowActions

    var body: some View {
        let id = chip.id
        Button("Rename…") { actions.send(.workspaces(.renameWorkspace(id: id))) }
            .accessibilityIdentifier("workspaces.menu.rename")
        Divider()
        Section(bar.rulesTitle) {
            Menu("These accounts") {
                ForEach(chip.accounts, id: \.name) { account in
                    Toggle(account.name, isOn: Binding(
                        get: { account.chosen },
                        set: { _ in actions.send(.workspaces(.toggleWorkspaceOwner(id: id, owner: account.name))) }
                    ))
                }
            }
            .accessibilityIdentifier("workspaces.menu.accounts")
            Menu("These folders") {
                if chip.folders.isEmpty {
                    Text(bar.noFolders)
                }
                ForEach(chip.folders, id: \.name) { folder in
                    Toggle(folder.name, isOn: Binding(
                        get: { folder.chosen },
                        set: { _ in actions.send(.workspaces(.toggleWorkspaceFolder(id: id, folder: folder.name))) }
                    ))
                }
            }
            .accessibilityIdentifier("workspaces.menu.folders")
            Button(chip.containsLabel) { actions.send(.workspaces(.setWorkspaceContains(id: id))) }
                .help(bar.containsHelp)
                .accessibilityIdentifier("workspaces.menu.contains")
            if chip.hasContains {
                Button("Match any name") { actions.send(.workspaces(.forgetWorkspaceContains(id: id))) }
                    .accessibilityIdentifier("workspaces.menu.match-any")
            }
        }
        Divider()
        Button(chip.addLabel) { actions.send(.workspaces(.addSelectedToWorkspace(id: id))) }
            .disabled(chip.toAdd == 0)
            .help(bar.addHelp)
            .accessibilityIdentifier("workspaces.menu.add-selected")
        Divider()
        Button("Delete Workspace…", role: .destructive) { actions.send(.workspaces(.deleteWorkspace(id: id))) }
            .accessibilityIdentifier("workspaces.menu.delete")
    }
}
