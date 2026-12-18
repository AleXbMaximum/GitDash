import ClientCache
import GitDashBinding
import SwiftUI

/// The open repository, in a sheet over the window. Three regions: the left column and the wide
/// pane are ways of looking at the repository, and the dock under them is where one types. The
/// header says which repository and how it stands; the footer holds the dock's tabs, the last
/// receipt and the actions that belong to the whole repository.
///
/// Each pane that another package fills is its own view in that package's folder; this file and
/// its neighbours draw only the frame around them.
struct DetailsSheet: View {
    let details: DetailsView
    let actions: WindowActions
    /// The window's size, which the sheet fills less its margin.
    let room: CGSize

    static let margin = CGSize(width: 40, height: 96)

    var body: some View {
        let context = DetailsContext(details: details, actions: actions)
        VStack(spacing: 0) {
            DetailsHeader(context: context)
            DetailsBody(context: context)
            DetailsFooter(context: context)
        }
        .foregroundStyle(Look.text1)
        .frame(
            width: max(MainWindow.minimumWidth - Self.margin.width, room.width - Self.margin.width),
            height: max(480, room.height - Self.margin.height)
        )
        .background { DetailsShortcuts(context: context) }
        .zoomed()
        .presentationBackground { WindowGlassBackdrop() }
        .preferredColorScheme(.dark)
        .interactiveDismissDisabled()
        .dialogs(cache: actions.cache, actions: actions, inDetails: true)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(details.frame.accessibleName)
        .accessibilityIdentifier("detail.sheet")
    }
}

/// The sheet's one presentation, for as long as Details is open. Stepping to another repository
/// changes what the sheet draws and never the sheet, and the client alone decides when it ends.
struct OpenDetails: Identifiable {
    let view: DetailsView
    var id: Int { 0 }
}

private struct DetailsPresenter: ViewModifier {
    let cache: ClientCache
    let actions: WindowActions
    let room: CGSize

    func body(content: Content) -> some View {
        content.sheet(item: Binding(get: { cache.details.map(OpenDetails.init) }, set: { _ in })) { open in
            DetailsSheet(details: open.view, actions: actions, room: room)
        }
    }
}

extension View {
    func detailsSheet(cache: ClientCache, actions: WindowActions, room: CGSize) -> some View {
        modifier(DetailsPresenter(cache: cache, actions: actions, room: room))
    }
}
