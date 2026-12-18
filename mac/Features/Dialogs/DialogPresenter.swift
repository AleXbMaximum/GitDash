import ClientCache
import GitDashBinding
import SwiftUI

/// The open dialog, told apart by its number so that a new one is a new sheet.
struct OpenDialog: Identifiable {
    let view: DialogView
    var id: UInt32 { view.number }
}

/// Shows the client's open dialog, or the sign-in, as a sheet of whatever is on top: the window,
/// or the Details sheet while it is open, since a sheet can only be presented from the one under
/// it. A sign-in over an open dialog is the dialog's to show.
private struct DialogPresenter: ViewModifier {
    let cache: ClientCache
    let actions: WindowActions
    let inDetails: Bool

    func body(content: Content) -> some View {
        content.sheet(item: Binding(get: { shown }, set: { _ in })) { open in
            DialogSheet(dialog: open.view, actions: actions)
                .zoomed()
                .preferredColorScheme(.dark)
        }
        .signInSheet(cache.signIn, actions: actions, isTop: isTop && shown == nil)
    }

    private var isTop: Bool { (cache.details != nil) == inDetails }

    private var shown: OpenDialog? {
        isTop ? cache.dialog.map(OpenDialog.init) : nil
    }
}

extension View {
    func dialogs(cache: ClientCache, actions: WindowActions, inDetails: Bool) -> some View {
        modifier(DialogPresenter(cache: cache, actions: actions, inDetails: inDetails))
    }
}
