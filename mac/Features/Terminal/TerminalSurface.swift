import AppKit
import ClientCache
import Foundation
import GitDashBinding
import SwiftTerm
import SwiftUI
import Synchronization

/// The terminal, drawn by SwiftTerm and fed by the client's process. A view is built when the tab
/// is shown and dropped when it is left; the process is not, so a new view attaches and is shown
/// what the process printed meanwhile.
struct TerminalSurface: NSViewRepresentable {
    let connection: ClientConnection
    let path: String
    let mount: UInt32
    let nativeCli: String?
    let exitedLine: String
    let onOpen: (TerminalHandle?) -> Void
    let onExit: () -> Void

    func makeCoordinator() -> TerminalSession {
        TerminalSession(
            connection: connection, path: path, mount: mount, nativeCli: nativeCli, exitedLine: exitedLine, onOpen: onOpen, onExit: onExit
        )
    }

    func makeNSView(context: Context) -> EmbeddedTerminalView {
        context.coordinator.terminal
    }

    func updateNSView(_ terminal: EmbeddedTerminalView, context: Context) {}

    static func dismantleNSView(_ terminal: EmbeddedTerminalView, coordinator: TerminalSession) {
        coordinator.detach()
    }
}

/// What the process's reader thread feeds. Bytes arrive on that thread and go straight to the
/// view's parser, which takes them from any thread; nothing here waits for the main thread, because
/// the client waits for a callback in flight when it ends a session. Once the view is gone the
/// bytes are dropped, and the parser is let go.
private nonisolated final class Feed: Sendable {
    private let sender = Mutex<TerminalFeedSender?>(nil)

    init(_ sender: TerminalFeedSender) {
        self.sender.withLock { $0 = sender }
    }

    func receive(_ bytes: Data) {
        guard let target = sender.withLock({ $0 }) else { return }
        target.feed(byteArray: [UInt8](bytes)[...])
    }

    func stop() {
        sender.withLock { $0 = nil }
    }
}

/// One view's session: the delegate that sends what is typed and the new size to the process, and
/// the attachment that feeds the view.
@MainActor
final class TerminalSession: NSObject, TerminalViewDelegate {
    let terminal: EmbeddedTerminalView
    private let connection: ClientConnection
    private let path: String
    private let mount: UInt32
    private let nativeCli: String?
    private let exitedLine: String
    private let onExit: () -> Void
    private let feed: Feed
    private let onOpen: (TerminalHandle?) -> Void
    private var attempted = false
    private var handle: TerminalHandle?
    private var exited = false

    init(
        connection: ClientConnection, path: String, mount: UInt32, nativeCli: String?, exitedLine: String,
        onOpen: @escaping (TerminalHandle?) -> Void, onExit: @escaping () -> Void
    ) {
        self.connection = connection
        self.path = path
        self.mount = mount
        self.nativeCli = nativeCli
        self.exitedLine = exitedLine
        self.onExit = onExit
        self.onOpen = onOpen
        terminal = EmbeddedTerminalView(
            frame: NSRect(x: 0, y: 0, width: 640, height: 240),
            font: NSFont.monospacedSystemFont(ofSize: 12, weight: .regular),
            options: TerminalOptions(scrollback: 5000)
        )
        feed = Feed(terminal.feedSender)
        super.init()
        terminal.terminalDelegate = self
        // The xterm cube, as the other host's terminal draws it; the default derives indices 16 to
        // 255 from the theme.
        terminal.ansi256PaletteStrategy = .xterm
        terminal.applyColors()
        terminal.setAccessibilityIdentifier("terminal.host")
        terminal.onLayout = { [weak self] in self?.attachOnce() }
        EscapeGuard.install()
    }

    /// Opens, or attaches to, the repository's process once the view knows how big it is.
    private func attachOnce() {
        guard !attempted, terminal.bounds.width > 1, terminal.bounds.height > 1 else { return }
        attempted = true
        let size = terminal.terminalDimensions
        let feed = feed
        let ended: @Sendable () -> Void = { [weak self] in
            Task { @MainActor in self?.sessionEnded() }
        }
        do {
            handle = try connection.openTerminal(
                path: path, columns: size.cols, rows: size.rows, mount: mount, nativeCli: nativeCli
            ) { bytes in
                if bytes.isEmpty { ended() } else { feed.receive(bytes) }
            }
        } catch {
            terminal.feed(text: "\r\n\u{1b}[31m\(error.localizedDescription)\u{1b}[0m\r\n")
        }
        Task { @MainActor [weak self] in
            guard let self else { return }
            onOpen(handle)
            if let handle, !exited {
                let current = terminal.terminalDimensions
                connection.resizeTerminal(handle: handle, columns: current.cols, rows: current.rows)
                terminal.window?.makeFirstResponder(terminal)
            }
        }
    }

    private func sessionEnded() {
        guard handle != nil, !exited else { return }
        exited = true
        terminal.feed(text: "\r\n\u{1b}[2m\(exitedLine)\u{1b}[0m\r\n")
        onExit()
    }

    /// The view is going away; the process stays.
    func detach() {
        if let handle { connection.detachTerminal(handle: handle) }
        handle = nil
        feed.stop()
        terminal.onLayout = nil
    }

    // MARK: TerminalViewDelegate

    func send(source: SwiftTerm.TerminalView, data: ArraySlice<UInt8>) {
        guard let handle, !exited else { return }
        connection.writeTerminal(handle: handle, bytes: data)
    }

    func sizeChanged(source: SwiftTerm.TerminalView, newCols: Int, newRows: Int) {
        guard let handle, !exited else { return }
        connection.resizeTerminal(handle: handle, columns: newCols, rows: newRows)
    }

    func setTerminalTitle(source: SwiftTerm.TerminalView, title: String) {}
    func hostCurrentDirectoryUpdate(source: SwiftTerm.TerminalView, directory: String?) {}
    func scrolled(source: SwiftTerm.TerminalView, position: Double) {}
    func rangeChanged(source: SwiftTerm.TerminalView, startY: Int, endY: Int) {}
}
