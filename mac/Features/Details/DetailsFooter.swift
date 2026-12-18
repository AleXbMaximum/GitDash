import GitDashBinding
import SwiftUI

/// One row, grouped by what each control affects: what is visible in this sheet, what just
/// happened, where else to open the repository, what moves commits, and the way out.
struct DetailsFooter: View {
    let context: DetailsContext

    var body: some View {
        // Beside the dock tabs when it fits, and above them when the actions leave no room.
        GlassEffectContainer(spacing: 8) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    dockTabs
                    receipt
                    Spacer(minLength: 8)
                    actions
                }
                VStack(alignment: .leading, spacing: 6) {
                    receipt
                    HStack(spacing: 8) {
                        dockTabs
                        Spacer(minLength: 8)
                        actions
                    }
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .frame(minHeight: 42)
        .band(.top)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(context.details.frame.accessibleName)
    }

    private var actions: some View {
        HStack(spacing: 8) {
            OpenInMenu(context: context)
            DetailsFooterActions(context: context)
            Button("Close") { close() }
                .buttonStyle(CommandButtonStyle())
                .keyboardShortcut(.cancelAction)
                .help("Close (Escape)")
                .accessibilityIdentifier("detail.close")
        }
    }

    /// The pane below is a toggle: pressing the open tab puts the dock away.
    private var dockTabs: some View {
        let dock = context.details.dock
        return Segmented(
            choices: context.details.frame.dockTabs.map {
                .init(id: $0.id, title: $0.title, chosen: dock.open && dock.tab == $0.id, help: $0.help)
            },
            height: Look.controlHeight,
            radius: Look.radiusControl
        ) { context.send(.pickDock(tab: $0)) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("The panel below")
        .accessibilityIdentifier("detail.dock-tabs")
    }

    /// The action just taken in the sheet wins over the list's own receipt, which can be a
    /// batch result from minutes ago.
    @ViewBuilder private var receipt: some View {
        let listed = context.cache.repositories[context.path]
        if let receipt = context.details.receipt ?? listed?.receipt {
            HStack(spacing: 4) {
                ReceiptMark(tone: receipt.tone)
                ReceiptLine(
                    receipt: receipt,
                    signIn: listed?.row?.signIn.map { account in
                        { context.actions.send(.credentials(.signIn(account: account))) }
                    },
                    resolve: { context.actions.send(.remoteSync(.resolve(path: context.path))) },
                    openStash: { context.send(.showSource(source: .stash)) }
                )
                .lineLimit(1)
                .accessibilityIdentifier("sync.detail.result")
            }
            .id(context.path)
            // A new result is read out; the one already there when a repository opens is not news.
            .onChange(of: receipt.message) { _, message in
                AccessibilityNotification.Announcement(message).post()
            }
        }
    }

    private func close() {
        if DetailsKeyboard.escapeTaken() { return }
        context.leave(to: nil)
    }
}

/// Where else to open this repository: the editor and the terminal program through the client, the
/// rest from what the view already holds.
struct OpenInMenu: View {
    let context: DetailsContext

    var body: some View {
        let address = context.cache.repositories[context.path]?.row?.webAddress
        Menu {
            Button { ExternalOpen.editor(context.path, actions: context.actions) } label: {
                Label { Text("VS Code") } icon: { Image(Glyph.codeXml.rawValue) }
            }
            .disabled(!ExternalOpen.hasEditor(context.actions))
            .accessibilityIdentifier("detail.open-in-editor")
            Button { ExternalOpen.terminal(context.path, actions: context.actions) } label: {
                Label { Text("Terminal") } icon: { Image(Glyph.terminal.rawValue) }
            }
            .disabled(!ExternalOpen.hasTerminal(context.actions))
            .accessibilityIdentifier("detail.open-in-terminal")
            Button { Effects.reveal(context.path) } label: {
                Label { Text("Finder") } icon: { Image(Glyph.folder.rawValue) }
            }
            .accessibilityIdentifier("detail.open-in-reveal")
            Button { address.map(Effects.open) } label: {
                Label { Text("Remote") } icon: { Image(Glyph.globe.rawValue) }
            }
            .disabled(address == nil)
            .help(context.cache.repositories[context.path]?.row?.webAddressHelp ?? "")
            .accessibilityIdentifier("detail.open-in-remote")
        } label: {
            HStack(spacing: 5) {
                Icon(.externalLink, 13)
                Text("Open in")
            }
        }
        .menuStyle(.button)
        .buttonStyle(CommandButtonStyle())
        .menuIndicator(.hidden)
        .fixedSize()
        .accessibilityIdentifier("detail.open-in")
    }
}
