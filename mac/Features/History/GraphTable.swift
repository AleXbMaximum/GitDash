import AppKit
import ClientCache
import GitDashBinding
import SwiftUI

/// The commit graph as an AppKit table: rows are reused as they scroll, and a patch reloads only
/// the rows whose commit changed, so three thousand commits cost what the screen shows.
struct GraphTable: NSViewRepresentable {
    let context: DetailsContext

    func makeCoordinator() -> Coordinator { Coordinator(context: context) }

    func makeNSView(context swiftUI: Context) -> NSScrollView {
        let table = GraphTableView()
        table.headerView = nil
        table.style = .plain
        table.backgroundColor = .clear
        table.usesAutomaticRowHeights = false
        table.intercellSpacing = .zero
        table.allowsEmptySelection = true
        table.allowsMultipleSelection = false
        table.addTableColumn(NSTableColumn(identifier: .init("commit")))
        table.dataSource = swiftUI.coordinator
        table.delegate = swiftUI.coordinator
        table.target = swiftUI.coordinator
        table.action = #selector(Coordinator.clicked)
        table.toggle = { [weak coordinator = swiftUI.coordinator] in coordinator?.toggleSelected() }
        table.openMenu = { [weak coordinator = swiftUI.coordinator] in coordinator?.openMenuOfSelected() }
        table.setAccessibilityLabel("Commits")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.contentView.postsBoundsChangedNotifications = true
        swiftUI.coordinator.attach(table: table, scroll: scroll)
        swiftUI.coordinator.update(context: context)
        return scroll
    }

    func updateNSView(_ view: NSScrollView, context swiftUI: Context) {
        swiftUI.coordinator.update(context: context)
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate, CommitRowCellDelegate {
        private var context: DetailsContext
        private weak var table: GraphTableView?
        private weak var scroll: NSScrollView?
        private var items: [GraphItem] = []
        private var drawn: CommitGraph?
        private var drawnOpening: UInt32?
        private var panelHeights: [PanelKey: CGFloat] = [:]
        private var askedAtRows = -1
        private var menus: HistoryMenus
        private var moreRefs: NSPopover?

        private struct PanelKey: Hashable {
            let sha: String
            let state: PanelState
            let width: Int
        }

        init(context: DetailsContext) {
            self.context = context
            menus = HistoryMenus(act: context.act, send: { context.actions.send($0) })
        }

        func attach(table: GraphTableView, scroll: NSScrollView) {
            self.table = table
            self.scroll = scroll
            NotificationCenter.default.addObserver(
                self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: scroll.contentView
            )
        }

        deinit { NotificationCenter.default.removeObserver(self) }

        // MARK: Patches

        func update(context: DetailsContext) {
            self.context = context
            menus.use(context.act)
            let cache = context.cache
            let graph = cache.graph
            let history = cache.history.flatMap { $0.opening == graph?.opening ? $0 : nil }
            menus.arrived(history?.menu)
            guard let table else { return }
            let panel = PanelState(loading: history?.loading ?? true, hasCommit: history?.commit != nil)
            let state = context.details.graph
            let next = graph.map {
                GraphItems.make(
                    graph: $0, expanded: history?.expanded, panel: panel,
                    growing: !$0.rows.isEmpty && (state.growing || !state.complete) ? state.growing : nil
                )
            } ?? []

            let selected = selectedSha()
            let shown = (items: items, graph: drawn, opening: drawnOpening)
            // Before the table is touched: it makes the rows it reloads at once, from these.
            items = next
            drawn = graph
            drawnOpening = graph?.opening
            if shown.opening != graph?.opening || shown.graph == nil {
                askedAtRows = -1
                table.reloadData()
                table.scroll(.zero)
            } else if let graph, let since = shown.graph?.version {
                let changed = graph.firstRowChanged(since: since)
                if next != shown.items {
                    apply(GraphItems.update(from: shown.items, to: next, firstRowChanged: changed), to: table)
                } else if graph.version != since {
                    reload(rowsFrom: changed, in: table)
                }
            }
            if let selected { select(sha: selected) }
            growIfNearEnd()
        }

        private func apply(_ update: GraphUpdate, to table: NSTableView) {
            table.beginUpdates()
            table.removeRows(at: update.removed, withAnimation: [])
            table.insertRows(at: update.inserted, withAnimation: [])
            table.endUpdates()
            if !update.reloaded.isEmpty {
                table.reloadData(forRowIndexes: update.reloaded, columnIndexes: [0])
            }
        }

        private func reload(rowsFrom first: Int, in table: NSTableView) {
            let rows = IndexSet(items.indices.filter {
                if case .commit(let row, _) = items[$0] { return row >= first }
                return false
            })
            if !rows.isEmpty { table.reloadData(forRowIndexes: rows, columnIndexes: [0]) }
        }

        // MARK: Selection and keys

        private func selectedSha() -> String? {
            guard let table, table.selectedRow >= 0, items.indices.contains(table.selectedRow) else { return nil }
            return sha(of: items[table.selectedRow])
        }

        private func sha(of item: GraphItem) -> String? {
            switch item {
            case .pinned(let row, _): row.sha
            case .commit(let index, _): drawn?.rows[index].sha
            case .pinNote, .panel, .footer: nil
            }
        }

        private func select(sha: String) {
            guard let row = items.firstIndex(where: { self.sha(of: $0) == sha }) else { return }
            table?.selectRowIndexes([row], byExtendingSelection: false)
        }

        @objc func clicked() {
            guard let table, table.clickedRow >= 0, items.indices.contains(table.clickedRow),
                  let sha = sha(of: items[table.clickedRow])
            else { return }
            toggleCommit(sha)
        }

        func toggleSelected() {
            if let sha = selectedSha() { toggleCommit(sha) }
        }

        func openMenuOfSelected() {
            guard let table, table.selectedRow >= 0,
                  let cell = table.view(atColumn: 0, row: table.selectedRow, makeIfNecessary: false) as? CommitRowCell
            else { return }
            cell.openMenuFromKeyboard()
        }

        func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool {
            items.indices.contains(row) && sha(of: items[row]) != nil
        }

        // MARK: Rows

        func numberOfRows(in tableView: NSTableView) -> Int { items.count }

        func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
            switch items[row] {
            case .pinned, .commit: LaneArt.rowHeight
            case .pinNote: 24
            case .footer: 40
            case .panel(let sha, let state): panelHeight(sha: sha, state: state, width: tableView.bounds.width)
            }
        }

        func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            guard let graph = drawn else { return nil }
            switch items[row] {
            case .pinned(let drawnRow, let open):
                return commitCell(tableView, drawnRow, lanes: 1, open: open)
            case .commit(let index, let open):
                return commitCell(tableView, graph.rows[index], lanes: Int(graph.lanes), open: open)
            case .pinNote:
                return hosted(tableView, PinNote(text: graph.words.pinned))
            case .panel:
                return hosted(tableView, CommitPanel(view: context.cache.history))
            case .footer(let growing):
                let context = context
                return hosted(tableView, GraphFooter(growing: growing, words: graph.words) { all in
                    context.send(.growGraph(all: all))
                })
            }
        }

        private func commitCell(_ table: NSTableView, _ row: DrawnRow, lanes: Int, open: Bool) -> NSView {
            let cell = table.makeView(withIdentifier: CommitRowCell.reuse, owner: nil) as? CommitRowCell ?? {
                let cell = CommitRowCell()
                cell.identifier = CommitRowCell.reuse
                return cell
            }()
            cell.configure(row: row, lanes: lanes, open: open, delegate: self)
            return cell
        }

        private func hosted<Content: View>(_ table: NSTableView, _ content: Content) -> NSView {
            if let cell = table.makeView(withIdentifier: HostingCell<Content>.identifier, owner: nil) as? HostingCell<Content> {
                cell.content = content
                return cell
            }
            return HostingCell(content)
        }

        private func panelHeight(sha: String, state: PanelState, width: CGFloat) -> CGFloat {
            let key = PanelKey(sha: sha, state: state, width: Int(width))
            if let known = panelHeights[key] { return known }
            let probe = NSHostingView(rootView: CommitPanel(view: context.cache.history).frame(width: width))
            let height = ceil(probe.fittingSize.height)
            panelHeights[key] = height
            return height
        }

        // MARK: Growing

        @objc private func scrolled() { growIfNearEnd() }

        /// Reading further back as the end comes into view, which is what makes the graph feel endless.
        /// A screenful before the end, so a deep scroll does not end in a stall.
        private func growIfNearEnd() {
            guard let scroll, let graph = drawn else { return }
            let state = context.details.graph
            guard !state.growing, !state.complete, askedAtRows != graph.rows.count else { return }
            let visible = scroll.contentView.bounds
            let content = scroll.documentView?.frame.height ?? 0
            guard content - visible.maxY < visible.height else { return }
            askedAtRows = graph.rows.count
            context.send(.growGraph(all: false))
        }

        // MARK: Row requests

        func toggleCommit(_ sha: String) {
            context.act.send(.history(.toggleCommit(sha: sha)))
        }

        func openMenu(of row: DrawnRow, reference: RefBadge?, in cell: CommitRowCell, at point: NSPoint) {
            moreRefs?.close()
            menus.ask(for: row, reference: reference, in: cell, at: point)
        }

        func showMoreRefs(of row: DrawnRow, in cell: CommitRowCell, from rect: NSRect) {
            moreRefs?.close()
            let popover = NSPopover()
            popover.behavior = .transient
            let refs = MoreRefs(row: row) { [weak self, weak cell] badge in
                guard let self, let cell else { return }
                self.moreRefs?.close()
                self.menus.ask(for: row, reference: badge, in: cell, at: NSPoint(x: rect.minX, y: rect.maxY + 2))
            }
            popover.contentViewController = NSHostingController(rootView: refs.zoomed())
            popover.show(relativeTo: rect, of: cell, preferredEdge: .maxY)
            moreRefs = popover
        }
    }
}

/// The refs a row folds behind `+n`, each one a button that opens its menu.
private struct MoreRefs: View {
    let row: DrawnRow
    let open: (RefBadge) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(row.moreRefs, id: \.name) { badge in
                Button(badge.label) { open(badge) }
                    .buttonStyle(.link)
                    .help(badge.name)
                    .accessibilityLabel("\(badge.name) actions")
            }
        }
        .padding(12)
        .accessibilityIdentifier("shell.hover-card")
    }
}

/// Return and Space open or close the commit; the menu key asks for its menu.
final class GraphTableView: NSTableView {
    var toggle: () -> Void = {}
    var openMenu: () -> Void = {}

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 36, 49, 76: toggle()
        case 110: openMenu()
        case 115 where numberOfRows > 0: selectFirstCommit(from: 0, step: 1)
        case 119 where numberOfRows > 0: selectFirstCommit(from: numberOfRows - 1, step: -1)
        default: super.keyDown(with: event)
        }
    }

    private func selectFirstCommit(from start: Int, step: Int) {
        var row = start
        while row >= 0, row < numberOfRows {
            if delegate?.tableView?(self, shouldSelectRow: row) == true {
                selectRowIndexes([row], byExtendingSelection: false)
                scrollRowToVisible(row)
                return
            }
            row += step
        }
    }
}
