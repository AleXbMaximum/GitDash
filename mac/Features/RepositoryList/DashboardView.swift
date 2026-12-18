import GitDashBinding
import ClientCache
import SwiftUI
import UniformTypeIdentifiers

/// The main window: the original docked layout over dark behind-window vibrancy and Liquid Glass controls.
struct DashboardView: View {
    let cache: ClientCache
    let actions: WindowActions
    let notices: Notices

    /// The window's size, which the Details sheet fills.
    @State private var room = CGSize(width: MainWindow.minimumWidth, height: MainWindow.minimumHeight)

    var body: some View {
        VStack(spacing: 0) {
            HeaderBar(cache: cache, actions: actions)
            if let listing = cache.listing {
                FilterBarView(listing: listing, idle: cache.idle, actions: actions)
                if let bar = listing.workspaces {
                    WorkspaceBarView(bar: bar, active: listing.activeWorkspace, idle: cache.idle, actions: actions)
                }
            }
            NoticeBanner(notices: notices)
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            if let listing = cache.listing {
                BatchToolbar(listing: listing, operations: cache.operations, idle: cache.idle, actions: actions)
            }
        }
        .foregroundStyle(Look.text1)
        .frame(
            minWidth: MainWindow.minimumWidth,
            maxWidth: MainWindow.maximumWidth / min(1, Zoom.shared.scale),
            minHeight: MainWindow.minimumHeight
        )
        .dropDestination(for: URL.self) { urls, _ in
            let folders = urls.filter(\.hasDirectoryPath)
            for folder in folders {
                actions.send(.catalog(.addFolder(path: folder.path(percentEncoded: false))))
            }
            return !folders.isEmpty
        }
        .accessibilityIdentifier("shell.drop.folder")
        .onGeometryChange(for: CGSize.self, of: \.size) { room = $0 }
        .detailsSheet(cache: cache, actions: actions, room: room)
        .dialogs(cache: cache, actions: actions, inDetails: false)
    }

    @ViewBuilder private var content: some View {
        if let empty = cache.listing?.empty {
            EmptyStateView(empty: empty, actions: actions)
        } else if let listing = cache.listing {
            switch listing.layout {
            case .list:
                RepositoryTable(cache: cache, actions: actions)
                    .accessibilityIdentifier("list.list")
            case .cards:
                RepositoryCards(cache: cache, actions: actions)
                    .accessibilityIdentifier("list.row.card-layout")
            }
        } else {
            ProgressView().controlSize(.small)
        }
    }
}

struct NoticeBanner: View {
    let notices: Notices

    var body: some View {
        ForEach(notices.messages) { message in
            HStack(spacing: 8) {
                Text(message.text).font(Look.font(12)).textSelection(.enabled)
                Spacer(minLength: 8)
                Button("Close") { notices.dismiss(message.id) }
                    .buttonStyle(LinkButtonStyle())
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(Look.accentSoft)
            .band(.bottom)
        }
    }
}

struct EmptyStateView: View {
    let empty: EmptyList
    let actions: WindowActions

    var body: some View {
        Placeholder(glyph: glyph, glyphSize: 26, title: empty.title, detail: empty.message) {
            switch empty.kind {
            case .failed:
                Button("Retry") { actions.send(.catalog(.rescan)) }
                    .buttonStyle(CommandButtonStyle())
                    .accessibilityIdentifier("list.state.error-retry")
                Button("Add folder…") { actions.chooseFolder() }
                    .buttonStyle(CommandButtonStyle(kind: .primary))
                    .accessibilityIdentifier("list.state.error-add-folder")
            case .noRepositories:
                Button("Add folder…") { actions.chooseFolder() }
                    .buttonStyle(CommandButtonStyle())
                    .accessibilityIdentifier("list.state.no-repositories-add")
            case .emptyWorkspace:
                Button("Show every repository") { actions.send(.workspaces(.showWorkspace(id: ""))) }
                    .buttonStyle(CommandButtonStyle())
                    .accessibilityIdentifier("list.state.workspace-empty-show-all")
            case .scanning, .noMatches:
                EmptyView()
            }
        }
        .accessibilityIdentifier(surface)
    }

    private var glyph: Glyph {
        switch empty.kind {
        case .failed: .triangleAlert
        case .scanning: .rotateCw
        case .noRepositories: .inbox
        case .emptyWorkspace: .layoutGrid
        case .noMatches: .listFilter
        }
    }

    private var surface: String {
        switch empty.kind {
        case .failed: "list.state.error"
        case .scanning: "list.state.scanning"
        case .noRepositories: "list.state.no-repositories"
        case .emptyWorkspace: "list.state.workspace-empty"
        case .noMatches: "list.state.no-match"
        }
    }
}
