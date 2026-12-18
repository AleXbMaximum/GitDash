import AppKit
import GitDashBinding
import ClientCache
import Observation
import UniformTypeIdentifiers

/// What the menu bar and the window's own controls ask for, in one place, so a command does the
/// same thing from a menu, a shortcut or a button.
@Observable
final class WindowActions: NSObject, NSMenuItemValidation {
    @ObservationIgnored let connection: ClientConnection
    @ObservationIgnored weak var window: NSWindow?
    /// Goes up each time Find is chosen; the search field takes focus when it changes.
    private(set) var findRequests = 0

    init(connection: ClientConnection) {
        self.connection = connection
    }

    var cache: ClientCache { connection.cache }

    func send(_ intent: Intent) {
        connection.send(intent)
    }

    /// The way a Details view acts on its repository: bound to the opening it was drawn from, so
    /// a press that lands after another repository opened is dropped by the client rather than
    /// applied to the new one.
    func inDetails(drawnFrom view: DetailsView) -> DetailsActions {
        DetailsActions(opening: view.number, actions: self)
    }

    func perform(_ command: WindowCommand) {
        switch command {
        case .find: findRequests += 1
        case .rescan: send(.catalog(.rescan))
        case .selectAllVisible: selectAll(true)
        case .selectNoneVisible: selectAll(false)
        case .push, .pushAllVisible, .saveOrSync, .syncAllVisible, .pull, .pullAllVisible:
            if let details = cache.details {
                send(.remoteSync(.detailTransfer(generation: details.transferGeneration, command: command, opening: details.number)))
            } else if let listing = cache.listing {
                send(.remoteSync(.batch(command: command, generation: listing.batchGeneration)))
            }
        }
    }

    /// Details offers the verbs its footer shows, and Push only where the footer's Push is enabled.
    private func canPressInDetails(_ details: DetailsView, push: Bool) -> Bool {
        guard cache.idle, !DetailsKeyboard.typing, case .transfer(let transfer) = details.frame.actions
        else { return false }
        return !push || transfer.canPush
    }

    /// A batch command runs when nothing else is on screen to answer, no text is being edited, and
    /// there is someone to act on.
    private func canPress(_ command: WindowCommand) -> Bool {
        guard cache.idle, cache.dialog == nil, !(window?.firstResponder is NSText),
              let listing = cache.listing else { return false }
        if let details = cache.details {
            return [.pull, .push, .saveOrSync].contains(command)
                && canPressInDetails(details, push: command == .push)
        }
        return listing.batchCommands.contains { $0.command == command && $0.available }
    }

    static func surface(of command: WindowCommand) -> String {
        switch command {
        case .find: "shell.command.find"
        case .rescan: "shell.command.rescan"
        case .selectAllVisible: "shell.command.select-all-visible"
        case .selectNoneVisible: "shell.command.select-none-visible"
        case .push: "shell.command.push"
        case .pushAllVisible: "shell.command.push-all-visible"
        case .saveOrSync: "shell.command.save-or-sync"
        case .syncAllVisible: "shell.command.sync-all-visible"
        case .pull: "shell.command.pull"
        case .pullAllVisible: "shell.command.pull-all-visible"
        }
    }

    /// While a text field is being edited, Select All is the text's; otherwise it is the list's.
    private func selectAll(_ on: Bool) {
        if on, let editor = window?.firstResponder as? NSText {
            editor.selectAll(nil)
            return
        }
        send(.filter(.selectVisible(on: on)))
    }

    func isEnabled(_ command: WindowCommand) -> Bool {
        switch command {
        case .rescan: cache.idle
        case .find, .selectAllVisible, .selectNoneVisible: cache.listing != nil
        case .push, .pushAllVisible, .saveOrSync, .syncAllVisible, .pull, .pullAllVisible:
            canPress(command)
        }
    }

    @objc func menuCommand(_ sender: NSMenuItem) {
        guard let command = sender.representedObject as? CommandBox else { return }
        perform(command.command)
    }

    @objc func zoomIn() { Zoom.shared.change(by: 10, limit: MainWindow.zoomLimit(of: window)) }
    @objc func zoomOut() { Zoom.shared.change(by: -10, limit: MainWindow.zoomLimit(of: window)) }
    @objc func zoomToActualSize() { Zoom.shared.reset() }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(zoomIn): return Zoom.shared.canGrow(limit: MainWindow.zoomLimit(of: window))
        case #selector(zoomOut): return Zoom.shared.canShrink
        case #selector(zoomToActualSize): return Zoom.shared.percent != Zoom.actual
        default: break
        }
        guard let command = item.representedObject as? CommandBox else { return true }
        return isEnabled(command.command)
    }

    func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        send(.catalog(.addFolder(path: url.path(percentEncoded: false))))
    }

    /// Keep the scope that opened the panel until the client checks it again.
    func chooseExportTarget(workspaceGeneration: UInt32?) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "gitdash-repos.tsv"
        panel.allowedContentTypes = ["tsv"].compactMap { UTType(filenameExtension: $0) }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        send(.transfer(.exportList(target: url.path(percentEncoded: false), workspaceGeneration: workspaceGeneration)))
    }

    func chooseRestoreList() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = ["tsv", "txt"].compactMap { UTType(filenameExtension: $0) }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        send(.transfer(.previewRestore(source: url.path(percentEncoded: false))))
    }
}

/// A window command carried by a menu item.
final class CommandBox: NSObject {
    let command: WindowCommand
    init(_ command: WindowCommand) { self.command = command }
}

/// Acts on the repository open in Details, for the opening captured when its view was drawn.
struct DetailsActions {
    let opening: UInt32
    let actions: WindowActions

    func send(_ act: DetailsAct) {
        actions.send(.details(.inDetails(opening: opening, act: act)))
    }
}
