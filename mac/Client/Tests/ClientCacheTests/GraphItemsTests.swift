import Foundation
import GitDashBinding
import Testing
@testable import ClientCache

@Suite("Graph items")
struct GraphItemsTests {
    private func row(_ sha: String) -> DrawnRow {
        DrawnRow(
            sha: sha, short: sha, subject: sha, author: "", time: "", timeHint: "", head: false,
            lane: Line(lane: 0, color: 0), through: [], froms: [], tos: [], refs: [], moreRefs: [], moreHint: ""
        )
    }

    private func graph(_ shas: [String], pinned: String? = nil) -> CommitGraph {
        let words = GraphWords(whole: "", partial: "", pinned: "", empty: "", reading: "", loadAllHint: "")
        return CommitGraph(
            first: GraphPage(
                opening: 1, keep: 0, rows: shas.map(row), lanes: 1, pinned: pinned.map(row), words: words
            ),
            version: 1
        )
    }

    private let reading = PanelState(loading: true, hasCommit: false)

    @Test func theExpandedCommitHasItsPanelUnderItAndAPinnedHeadItsNote() {
        let items = GraphItems.make(
            graph: graph(["a", "b"], pinned: "p"), expanded: "b", panel: reading, growing: false
        )
        #expect(items == [
            .pinned(row("p"), open: false), .pinNote, .commit(0, open: false),
            .commit(1, open: true), .panel("b", reading), .footer(growing: false),
        ])
        let none = GraphItems.make(graph: graph(["a"]), expanded: nil, panel: reading, growing: nil)
        #expect(none == [.commit(0, open: false)])
    }

    @Test func aPageOfNewRowsInsertsAtTheEndAndOpeningACommitInsertsOnlyItsPanel() {
        let before = GraphItems.make(graph: graph(["a", "b"]), expanded: nil, panel: reading, growing: false)
        let more = GraphItems.make(graph: graph(["a", "b", "c", "d"]), expanded: nil, panel: reading, growing: false)
        let grown = GraphItems.update(from: before, to: more, firstRowChanged: 2)
        #expect(grown.inserted == [2, 3] && grown.removed.isEmpty && grown.reloaded.isEmpty)

        let opened = GraphItems.make(graph: graph(["a", "b", "c", "d"]), expanded: "b", panel: reading, growing: false)
        let panel = GraphItems.update(from: more, to: opened, firstRowChanged: 4)
        #expect(panel.removed == [1] && panel.inserted == [1, 2], "the row turns open and the panel arrives")
        #expect(panel.reloaded.isEmpty)
    }

    @Test func aRewrittenTailReloadsTheRowsThatStayButAreOtherCommits() {
        let old = GraphItems.make(graph: graph(["a", "b", "c"]), expanded: nil, panel: reading, growing: nil)
        let new = GraphItems.make(graph: graph(["a", "x", "y"]), expanded: nil, panel: reading, growing: nil)
        let update = GraphItems.update(from: old, to: new, firstRowChanged: 1)
        #expect(update.reloaded == [1, 2] && update.inserted.isEmpty && update.removed.isEmpty)
    }
}
