import AppKit
import GitDashBinding
import ClientCache
import SwiftUI

/// The grouped list: an AppKit table, for its keyboard, accessibility and reuse, with each row
/// drawn in SwiftUI from its own model, so a patch to one repository redraws one row.
struct RepositoryTable: NSViewRepresentable {
    let cache: ClientCache
    let actions: WindowActions

    func makeCoordinator() -> Coordinator { Coordinator(cache: cache, actions: actions) }

    func makeNSView(context: Context) -> NSScrollView {
        let table = RepositoryTableView()
        table.headerView = nil
        table.style = .plain
        table.backgroundColor = .clear
        table.gridStyleMask = []
        table.floatsGroupRows = true
        table.usesAutomaticRowHeights = false
        table.intercellSpacing = NSSize(width: 0, height: 0)
        table.allowsEmptySelection = true
        table.addTableColumn(NSTableColumn(identifier: .init("repository")))
        table.dataSource = context.coordinator
        table.delegate = context.coordinator
        table.toggle = { [weak coordinator = context.coordinator] in coordinator?.toggleSelectedRow() }
        table.open = { [weak coordinator = context.coordinator] in coordinator?.openSelectedRow() }
        table.target = context.coordinator
        table.doubleAction = #selector(Coordinator.openClickedRow)
        table.setAccessibilityIdentifier("list.list")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        context.coordinator.table = table
        context.coordinator.reload()
        return scroll
    }

    func updateNSView(_ view: NSScrollView, context: Context) {
        // Read here so that SwiftUI calls again when the list's shape changes.
        _ = cache.structure
        _ = cache.listing?.groups
        _ = cache.listing?.density
        context.coordinator.reload()
    }

    enum Item: Equatable {
        case group(GroupView)
        case repository(String)
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate {
        let cache: ClientCache
        let actions: WindowActions
        weak var table: NSTableView?
        private var items: [Item] = []
        private var density: Density = .standard

        init(cache: ClientCache, actions: WindowActions) {
            self.cache = cache
            self.actions = actions
        }

        func reload() {
            let groups = cache.listing?.groups ?? []
            let items = groups.flatMap { group in
                [Item.group(group)] + group.paths.map(Item.repository)
            }
            let density = cache.listing?.density ?? .standard
            guard items != self.items || density != self.density else { return }
            let selected = table.flatMap { table in
                table.selectedRow >= 0 && table.selectedRow < self.items.count ? self.items[table.selectedRow] : nil
            }
            self.items = items
            self.density = density
            table?.reloadData()
            if let selected, let row = items.firstIndex(of: selected) {
                table?.selectRowIndexes([row], byExtendingSelection: false)
            }
        }

        func numberOfRows(in tableView: NSTableView) -> Int { items.count }

        func tableView(_ tableView: NSTableView, isGroupRow row: Int) -> Bool {
            if case .group = items[row] { return true }
            return false
        }

        func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
            switch items[row] {
            // A heading's 28 points and the line under it, and the line over every heading but the first.
            case .group: row == 0 ? 29 : 30
            case .repository: density == .compact ? 28 : 46
            }
        }

        func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
            let view = tableView.makeView(withIdentifier: ListRowView.identifier, owner: nil) as? ListRowView
                ?? ListRowView()
            switch items[row] {
            case .group:
                view.kind = row == 0 ? .firstGroup : .group
            case .repository:
                let next = items.indices.contains(row + 1) ? items[row + 1] : nil
                if case .repository = next { view.kind = .separated } else { view.kind = .last }
            }
            return view
        }

        func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool {
            if case .repository = items[row] { return true }
            return false
        }

        func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            switch items[row] {
            case .group(let group):
                let content = GroupHeader(group: group, actions: actions)
                return cell(tableView, content)
            case .repository(let path):
                let content = RepositoryRow(model: cache.repository(path), actions: actions)
                return cell(tableView, content)
            }
        }

        private func cell<Content: View>(_ table: NSTableView, _ content: Content) -> NSView {
            if let reused = table.makeView(withIdentifier: HostingCell<Content>.identifier, owner: nil)
                as? HostingCell<Content>
            {
                reused.content = content
                return reused
            }
            return HostingCell(content)
        }

        /// A double click opens Details for the row under the pointer.
        @objc func openClickedRow() {
            guard let table, table.clickedRow >= 0 else { return }
            open(row: table.clickedRow)
        }

        func openSelectedRow() {
            guard let table else { return }
            open(row: table.selectedRow)
        }

        private func open(row: Int) {
            guard items.indices.contains(row), case .repository(let path) = items[row] else { return }
            actions.send(.details(.openDetails(path: path)))
        }

        func toggleSelectedRow() {
            guard let table, table.selectedRow >= 0, case .repository(let path) = items[table.selectedRow],
                  let place = cache.repositories[path]?.place, place.outsideStatusHelp == nil
            else { return }
            actions.send(.filter(.select(path: path, on: !place.selected)))
        }
    }
}

/// Space toggles the focused row in the batch and Return opens it in Details; the arrow keys,
/// Home and End are the table's own.
final class RepositoryTableView: NSTableView {
    var toggle: (() -> Void)?
    var open: (() -> Void)?

    /// The focused row is ringed while the keyboard moves through the list, not after a click.
    var keyboardDriven = false {
        didSet {
            guard keyboardDriven != oldValue else { return }
            enumerateAvailableRowViews { view, _ in view.needsDisplay = true }
        }
    }

    override func mouseDown(with event: NSEvent) {
        keyboardDriven = false
        super.mouseDown(with: event)
    }

    /// The list has the keyboard from the start, as in the Finder, unless something else took it.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard let window, window.firstResponder === window else { return }
        window.makeFirstResponder(self)
    }

    override func keyDown(with event: NSEvent) {
        keyboardDriven = true
        let bare = event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty
        if event.charactersIgnoringModifiers == " ", bare {
            toggle?()
            return
        }
        if bare, !event.isARepeat, event.keyCode == 36 || event.keyCode == 76 {
            open?()
            return
        }
        super.keyDown(with: event)
    }
}

/// The decoration under a row: the pointer's ground, the line between two repositories of one
/// group, the lines around a group's heading, and the keyboard's ring. Never a selection fill: the
/// checkbox is what selects.
final class ListRowView: NSTableRowView {
    static let identifier = NSUserInterfaceItemIdentifier("ListRowView")

    enum Kind { case firstGroup, group, separated, last }
    var kind = Kind.last { didSet { needsDisplay = true } }
    private var hovered = false { didSet { if hovered != oldValue { needsDisplay = true } } }

    init() {
        super.init(frame: .zero)
        identifier = Self.identifier
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self
        ))
    }

    override func mouseEntered(with event: NSEvent) { hovered = true }
    override func mouseExited(with event: NSEvent) { hovered = false }

    override func prepareForReuse() {
        super.prepareForReuse()
        hovered = false
    }

    override func drawBackground(in dirtyRect: NSRect) {
        let groupRow = kind == .group || kind == .firstGroup
        if groupRow {
            // Only a floating heading needs to hide text scrolling underneath it.
            NSColor(isFloating ? Look.content : Look.glassInset).setFill()
            bounds.fill()
        } else if hovered {
            NSColor(Look.glassHover).setFill()
            bounds.fill()
        }
        let bottom = isFlipped ? bounds.maxY - 1 : bounds.minY
        let top = isFlipped ? bounds.minY : bounds.maxY - 1
        switch kind {
        case .firstGroup, .group:
            NSColor(Look.borderSoft).setFill()
            NSRect(x: 0, y: bottom, width: bounds.width, height: 1).fill()
            if kind == .group {
                NSColor(Look.borderStrong).setFill()
                NSRect(x: 0, y: top, width: bounds.width, height: 1).fill()
            }
        case .separated:
            NSColor(Look.borderSoft).setFill()
            NSRect(x: 42, y: bottom, width: max(0, bounds.width - 54), height: 1).fill()
        case .last:
            break
        }
    }

    override func drawSelection(in dirtyRect: NSRect) {
        guard let table = superview as? RepositoryTableView, table.keyboardDriven, isEmphasized else { return }
        let ring = NSBezierPath(rect: bounds.insetBy(dx: 1, dy: 1))
        ring.lineWidth = 2
        NSColor(Look.accent).setStroke()
        ring.stroke()
    }

    override func drawSeparator(in dirtyRect: NSRect) {}
}

struct GroupHeader: View {
    let group: GroupView
    let actions: WindowActions

    var body: some View {
        HStack(spacing: 6) {
            BatchCheck(state: group.selection == .all ? .on : mixed ? .mixed : .off, label: group.selectLabel) {
                actions.send(.filter(.selectGroup(id: group.id, on: $0)))
            }
            .disabled(group.selection == .unavailable)
            .help(group.selectLabel)
            .accessibilityIdentifier("list.group.check")
            switch group.kind {
            case .pinned:
                Icon(.pin, 11).foregroundStyle(Look.text1)
            case .owner, .folder:
                Circle().fill(Look.owner(group.palette)).frame(width: 7, height: 7)
            }
            Text(group.title)
                .font(Look.mono(12, .semibold))
                .foregroundStyle(Look.text1)
                .lineLimit(1)
                .frame(minWidth: 80, maxWidth: 420, alignment: .leading)
                .fixedSize()
                .help(group.scope)
                .accessibilityIdentifier("list.group.title")
            Text(group.paths.count, format: .number)
                .font(Look.font(11))
                .foregroundStyle(Look.text2)
                .lineLimit(1)
                .frame(width: 32, alignment: .leading)
                .accessibilityIdentifier("list.group.count")
            Spacer(minLength: 0)
            if let account = group.account, case .signedOut(let label, let help)? = group.signIn {
                Button(label) { actions.send(.credentials(.signIn(account: account))) }
                    .buttonStyle(SignInStyle())
                    .help(help)
                    .accessibilityIdentifier("list.group.sign-in")
            }
        }
        .padding(.vertical, 4)
        .padding(.horizontal, 10)
        .frame(maxHeight: .infinity)
        .contentShape(Rectangle())
        .contextMenu {
            Button(group.newWorkspaceLabel) { actions.send(.workspaces(.newWorkspace(group: group.id))) }
                .accessibilityIdentifier("list.group.new-workspace")
            if case .signedIn(let signOut, let scope)? = group.signIn {
                Button(signOut) { actions.send(.credentials(.signOut(scope: scope))) }
                    .accessibilityIdentifier("list.group.sign-out")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("list.group.menu")
    }

    private var mixed: Bool { group.selection == .some }
}

/// An invitation, not a failure: quiet until the pointer reaches it.
private struct SignInStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration)
    }

    private struct Drawn: View {
        let configuration: Configuration
        @State private var hovered = false

        var body: some View {
            configuration.label
                .font(Look.font(11))
                .foregroundStyle(hovered ? Look.accent : Look.text2)
                .padding(.vertical, 1)
                .padding(.horizontal, 8)
                .frame(minHeight: 18)
                .overlay(RoundedRectangle(cornerRadius: Look.radiusControl)
                    .strokeBorder(hovered ? Look.accent : Look.border, lineWidth: 1))
                .contentShape(Rectangle())
                .onHover { hovered = $0 }
        }
    }
}
