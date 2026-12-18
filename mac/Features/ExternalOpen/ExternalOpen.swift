import AppKit

/// Opening a repository in the editor or terminal program. The client finds and starts the
/// program; this only says so when it could not.
@MainActor
enum ExternalOpen {
    static func editor(_ path: String, actions: WindowActions) {
        report(actions.connection.openInEditor(path))
    }

    static func terminal(_ path: String, actions: WindowActions) {
        report(actions.connection.openInTerminal(path))
    }

    static func hasEditor(_ actions: WindowActions) -> Bool { actions.connection.hasEditor }
    static func hasTerminal(_ actions: WindowActions) -> Bool { actions.connection.hasTerminal }

    private static func report(_ failure: String?) {
        guard let failure else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = failure
        if let window = NSApp.keyWindow {
            alert.beginSheetModal(for: window)
        } else {
            alert.runModal()
        }
    }
}
