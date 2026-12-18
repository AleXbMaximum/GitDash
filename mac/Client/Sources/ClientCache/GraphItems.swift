import Foundation
import GitDashBinding

/// What the commit table has a row for, in order. The expanded commit's panel sits under its row,
/// and a HEAD that is outside the loaded history is pinned above the rest with a note below it.
public enum GraphItem: Equatable, Sendable {
    case pinned(DrawnRow, open: Bool)
    case pinNote
    case commit(Int, open: Bool)
    case panel(String, PanelState)
    case footer(growing: Bool)
}

/// What a commit's panel says: the commit is being read, or it is read, or it could not be.
public struct PanelState: Hashable, Sendable {
    public var loading: Bool
    public var hasCommit: Bool

    public init(loading: Bool, hasCommit: Bool) {
        self.loading = loading
        self.hasCommit = hasCommit
    }
}

/// How the table gets from the rows it shows to the ones it should: rows inserted and removed where
/// the lists differ, and the rows that stay but whose commit is another one.
public struct GraphUpdate: Equatable, Sendable {
    public var removed: IndexSet
    public var inserted: IndexSet
    /// Indexes in the new list.
    public var reloaded: IndexSet
}

public enum GraphItems {
    /// `growing` is `nil` when no footer is wanted: the history is whole, or there is none.
    public static func make(
        graph: CommitGraph, expanded: String?, panel: PanelState, growing: Bool?
    ) -> [GraphItem] {
        var items: [GraphItem] = []
        items.reserveCapacity(graph.rows.count + 4)
        if let pinned = graph.pinned {
            let open = pinned.sha == expanded
            items.append(.pinned(pinned, open: open))
            if open { items.append(.panel(pinned.sha, panel)) }
            items.append(.pinNote)
        }
        for (index, row) in graph.rows.enumerated() {
            let open = row.sha == expanded
            items.append(.commit(index, open: open))
            if open { items.append(.panel(row.sha, panel)) }
        }
        if let growing { items.append(.footer(growing: growing)) }
        return items
    }

    /// `firstRowChanged` is the first commit row whose commit differs from the one drawn before.
    public static func update(from old: [GraphItem], to new: [GraphItem], firstRowChanged: Int) -> GraphUpdate {
        let difference = new.difference(from: old)
        var removed = IndexSet()
        var inserted = IndexSet()
        for change in difference {
            switch change {
            case .remove(let offset, _, _): removed.insert(offset)
            case .insert(let offset, _, _): inserted.insert(offset)
            }
        }
        var reloaded = IndexSet()
        for (offset, item) in new.enumerated() where !inserted.contains(offset) {
            if case .commit(let row, _) = item, row >= firstRowChanged { reloaded.insert(offset) }
        }
        return GraphUpdate(removed: removed, inserted: inserted, reloaded: reloaded)
    }
}
