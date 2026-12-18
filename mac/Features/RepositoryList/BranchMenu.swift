import GitDashBinding
import ClientCache
import SwiftUI

/// The branch chip, which switches branches.
struct BranchMenu: View {
    let row: Row
    let actions: WindowActions
    /// Bordered, as in Details' header, rather than quiet text in a row.
    var framed = false

    var body: some View {
        if framed {
            menu.buttonStyle(ChipButtonStyle())
        } else {
            menu.buttonStyle(QuietButtonStyle())
        }
    }

    private var menu: some View {
        let picker = row.branch
        return Menu {
            entries(picker.local)
            if !picker.remote.top.isEmpty || !picker.remote.groups.isEmpty {
                Divider()
                Section(picker.remoteTitle) { entries(picker.remote) }
                    .accessibilityIdentifier("list.branch.remote-section")
            }
            Divider()
            Button("New Branch…") { actions.send(.branch(.askNewBranch(path: row.path))) }
                .disabled(!picker.canCreate || !actions.cache.idle)
                .help(picker.createHelp)
                .accessibilityIdentifier("list.branch.new")
        } label: {
            HStack(spacing: 3) {
                Text(picker.label)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .accessibilityIdentifier("list.branch.menu")
                Text("▾").foregroundStyle(Look.text3)
            }
            .font(Look.font(framed ? 12 : 11, .medium))
            .foregroundStyle(Look.text2)
            .padding(.horizontal, framed ? 0 : 5)
            .frame(minHeight: 18)
        }
        .menuStyle(.button)
        .menuIndicator(.hidden)
        .fixedSize(horizontal: false, vertical: true)
        .help(picker.help)
        .accessibilityLabel(picker.label)
        .accessibilityIdentifier("list.row.branch-chip")
    }

    @ViewBuilder
    private func entries(_ choices: BranchChoices) -> some View {
        ForEach(choices.top, id: \.branch) { entry($0) }
        ForEach(choices.groups, id: \.name) { group in
            Menu(group.name) {
                ForEach(group.branches, id: \.branch) { entry($0) }
            }
        }
    }

    private func entry(_ choice: BranchChoice) -> some View {
        Toggle(choice.title, isOn: Binding(
            get: { choice.current },
            set: { _ in actions.send(.catalog(.checkout(path: row.path, branch: choice.branch))) }
        ))
        .disabled(choice.current || choice.busy != nil || !actions.cache.idle)
        .help(choice.busy ?? "")
        .accessibilityIdentifier("list.branch.entry")
    }
}
