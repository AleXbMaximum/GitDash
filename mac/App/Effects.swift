import AppKit
import GitDashBinding
import Observation
import UniformTypeIdentifiers
import UserNotifications

/// What only the app can do for the client.
enum Effects {
    static func perform(_ effect: PlatformEffect, notices: Notices) {
        switch effect {
        case .notice(let message):
            notices.show(message)
        case .reveal(let path):
            NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: path)])
        case .announce(let title, let body):
            announce(title: title, body: body)
        case .openUrl(let url):
            open(url)
        }
    }

    /// The client sends one only while the user wants them. macOS is asked for permission when
    /// the first is due, and never waited for: the answer arrives on a task of its own, and a
    /// notice that was refused is dropped.
    private static func announce(title: String, body: String) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        Task {
            let center = UNUserNotificationCenter.current()
            if await center.notificationSettings().authorizationStatus == .notDetermined {
                _ = try? await center.requestAuthorization(options: [.alert])
            }
            switch await center.notificationSettings().authorizationStatus {
            case .authorized, .provisional, .ephemeral:
                try? await center.add(request)
            case .notDetermined, .denied:
                break
            @unknown default:
                break
            }
        }
    }

    static func reveal(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(filePath: path)])
    }

    static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    /// Where to write an archive of a commit. The panel is the confirmation: nothing in the
    /// repository changes until a place is picked, and cancelling sends nothing.
    static func pickArchiveTarget(suggested: String, in window: NSWindow?, then done: @escaping @MainActor (String) -> Void) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggested
        panel.prompt = "Archive"
        panel.canCreateDirectories = true
        panel.allowedContentTypes = ["zip", "tar", "tgz"].compactMap { UTType(filenameExtension: $0) }
        let finish: @MainActor (NSApplication.ModalResponse) -> Void = { response in
            if response == .OK, let url = panel.url { done(url.path) }
        }
        if let window {
            panel.beginSheetModal(for: window) { response in Task { @MainActor in finish(response) } }
        } else {
            finish(panel.runModal())
        }
    }

    static func open(_ address: String) {
        // The client sends web addresses only; anything else is not the browser's to open.
        guard let url = URL(string: address), ["http", "https"].contains(url.scheme?.lowercased()) else { return }
        NSWorkspace.shared.open(url)
    }
}

/// What the client said that belongs to no screen, shown until the user puts it away.
@Observable
final class Notices {
    private(set) var messages: [Message] = []

    struct Message: Identifiable {
        let id: Int
        let text: String
    }

    private var next = 0

    func show(_ text: String) {
        next += 1
        messages.append(Message(id: next, text: text))
    }

    func dismiss(_ id: Int) {
        messages.removeAll { $0.id == id }
    }
}
