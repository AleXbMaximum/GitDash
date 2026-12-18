import GitDashBinding
import ClientCache
import SwiftUI

/// The context menu of a row or a card.
struct RowMenu: View {
    let row: Row
    let place: Place
    let actions: WindowActions

    var body: some View {
        let idle = actions.cache.idle
        if row.canUpdate {
            Button("Show Details") { actions.send(.details(.openDetails(path: row.path))) }
                .accessibilityIdentifier("list.menu.show-details")
            Divider()
            Menu("Pull With") {
                Button("Merge…") { actions.send(.remoteSync(.pullWith(path: row.path, method: .merge))) }
                    .disabled(!row.pullWith.available || !idle)
                    .help(row.pullWith.mergeHelp)
                    .accessibilityIdentifier("list.menu.pull-merge")
                Button("Rebase…") { actions.send(.remoteSync(.pullWith(path: row.path, method: .rebase))) }
                    .disabled(!row.pullWith.available || !idle)
                    .help(row.pullWith.rebaseHelp)
                    .accessibilityIdentifier("list.menu.pull-rebase")
            }
            .accessibilityIdentifier("list.menu.pull-with")
            Divider()
        }
        Button("Fetch All Remotes") { actions.send(.remoteSync(.fetchAllRemotes(path: row.path))) }
            .disabled(!idle)
            .help(row.actions.fetchAllRemotesHelp)
            .accessibilityIdentifier("list.menu.fetch-all-remotes")
        Divider()
        Button(place.pinned ? "Unpin" : "Pin to Top") {
            actions.send(.filter(.pin(path: row.path, on: !place.pinned)))
        }
        .accessibilityIdentifier("list.menu.pin")
        Button(place.hidden ? "Unhide" : "Hide from List") {
            actions.send(.filter(.hide(path: row.path, on: !place.hidden)))
        }
        .accessibilityIdentifier("list.menu.hide")
        if let chips = actions.cache.listing?.workspaces?.chips, !chips.isEmpty {
            Menu("Workspaces") {
                ForEach(chips, id: \.id) { chip in
                    let member = place.workspaces.contains(chip.id)
                    let covered = place.covered.contains(chip.id)
                    Toggle(chip.name, isOn: Binding(
                        get: { member },
                        set: { _ in
                            actions.send(.workspaces(.setWorkspaceMember(id: chip.id, path: row.path, on: !member)))
                        }
                    ))
                    .disabled(covered)
                    .help(covered ? chip.coveredHelp : "")
                }
            }
            .accessibilityIdentifier("list.menu.workspaces")
        }
        if let unavailable = row.pushAccess.unavailable {
            Button(row.pushAccess.title) {}
                .disabled(true)
                .help(unavailable)
                .accessibilityIdentifier("list.menu.push-access-none")
        } else {
            Menu(row.pushAccess.title) {
                ForEach(row.pushAccess.choices, id: \.access) { choice in
                    Toggle(choice.title, isOn: Binding(
                        get: { choice.chosen },
                        set: { _ in actions.send(.remoteSync(.setPushAccess(path: row.path, access: choice.access))) }
                    ))
                    .disabled(!idle)
                    .help(choice.help)
                    .accessibilityIdentifier(Self.surface(of: choice.access))
                }
            }
            .accessibilityIdentifier("list.menu.push-access")
        }
        Divider()
        let chatWith = actions.cache.agent?.chatWith ?? []
        if !chatWith.isEmpty {
            Menu("Chat With") {
                ForEach(chatWith, id: \.provider) { entry in
                    Button(entry.label) {
                        actions.send(.agentChat(.chatWith(path: row.path, provider: entry.provider)))
                    }
                    .help(entry.title)
                }
            }
            .accessibilityIdentifier("list.menu.chat-with")
        }
        Button(ClientConnection.openInEditorTitle) { ExternalOpen.editor(row.path, actions: actions) }
            .disabled(!ExternalOpen.hasEditor(actions))
            .accessibilityIdentifier("list.menu.open-editor")
        Button("Open in Terminal") { ExternalOpen.terminal(row.path, actions: actions) }
            .disabled(!ExternalOpen.hasTerminal(actions))
            .accessibilityIdentifier("list.menu.open-terminal")
        Button(ClientConnection.revealTitle) { Effects.reveal(row.path) }
            .accessibilityIdentifier("list.menu.reveal")
        Divider()
        Button("Open in Browser") { row.webAddress.map(Effects.open) }
            .disabled(row.webAddress == nil)
            .accessibilityIdentifier("list.menu.open-remote")
        Button("Copy Path") { Effects.copy(row.path) }
            .accessibilityIdentifier("list.menu.copy-path")
        Button("Copy Remote URL") { Effects.copy(row.remote) }
            .disabled(row.remote.isEmpty)
            .accessibilityIdentifier("list.menu.copy-remote")
    }

    private static func surface(of access: Access) -> String {
        switch access {
        case .unknown: "list.menu.push-access-automatic"
        case .writable: "list.menu.push-access-writable"
        case .readonly: "list.menu.push-access-readonly"
        }
    }
}
