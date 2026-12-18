import AppKit
import GitDashBinding

/// The menu of a commit or of one of its refs. Rust writes it, by what was pressed, and sends it a
/// moment after the press; this asks for it, shows it where the press was, and tells Rust which
/// item was chosen or that the menu closed.
@MainActor
final class HistoryMenus: NSObject {
    private struct Request {
        let sha: String
        let reference: String?
        let place: HistorySurfaces.Menu
        let anchor: NSView
        let point: NSPoint
    }

    private var act: DetailsActions
    private let send: (Intent) -> Void
    private var pending: Request?
    private var shown: HistoryMenu?

    init(act: DetailsActions, send: @escaping (Intent) -> Void) {
        self.act = act
        self.send = send
    }

    func use(_ act: DetailsActions) {
        self.act = act
    }

    func ask(for row: DrawnRow, reference: RefBadge?, in view: NSView, at point: NSPoint) {
        let place: HistorySurfaces.Menu = switch reference?.kind {
        case nil: .commit
        case .local, .remote: .branch
        case .tag: .tag
        }
        pending = Request(sha: row.sha, reference: reference?.name, place: place, anchor: view, point: point)
        act.send(.history(.openHistoryMenu(sha: row.sha, reference: reference?.name)))
    }

    /// Called with whatever menu the client holds; it is shown once, for the press that asked.
    func arrived(_ menu: HistoryMenu?) {
        guard let menu, let request = pending, menu.sha == request.sha, menu.reference == request.reference else { return }
        pending = nil
        // Not inside the update that brought it: showing a menu runs its own event loop.
        DispatchQueue.main.async { [self] in present(menu, for: request) }
    }

    private func present(_ menu: HistoryMenu, for request: Request) {
        shown = menu
        let native = NSMenu()
        native.autoenablesItems = false
        native.setAccessibilityIdentifier(HistorySurfaces.surface(of: request.place))
        for (index, item) in menu.items.enumerated() {
            if item.divider, index > 0 { native.addItem(.separator()) }
            let entry = NSMenuItem(title: item.label, action: #selector(chose(_:)), keyEquivalent: "")
            entry.target = self
            entry.tag = index
            entry.isEnabled = item.enabled
            entry.toolTip = item.title
            if item.danger {
                entry.attributedTitle = NSAttributedString(
                    string: item.label, attributes: [.foregroundColor: NSColor.systemRed]
                )
            }
            if let id = HistorySurfaces.menuItem(request.place, action: item.action) {
                entry.setAccessibilityIdentifier(id)
            }
            native.addItem(entry)
        }
        // The item's action has run when this returns, so the close always comes after the choice.
        native.popUp(positioning: nil, at: request.point, in: request.anchor)
        shown = nil
        act.send(.history(.closeHistoryMenu(sha: request.sha, reference: request.reference)))
    }

    @objc private func chose(_ entry: NSMenuItem) {
        guard let menu = shown, menu.items.indices.contains(entry.tag) else { return }
        let item = menu.items[entry.tag]
        switch item.effect {
        case .choose:
            act.send(.history(.chooseHistoryMenuItem(index: UInt32(entry.tag))))
        case .copy(let text):
            Effects.copy(text)
        case .archive(let path, let reference, let suggested):
            Effects.pickArchiveTarget(suggested: suggested, in: NSApp.keyWindow) { [self] out in
                writeArchive(path: path, reference: reference, to: out)
            }
        }
    }

    /// Where the save panel's answer goes: the one place that names the intent that writes it.
    private func writeArchive(path: String, reference: String, to out: String) {
        // Top level, not through the opening: the answer runs even when Details has moved on.
        send(.branch(.archive(path: path, reference: reference, out: out)))
    }
}
