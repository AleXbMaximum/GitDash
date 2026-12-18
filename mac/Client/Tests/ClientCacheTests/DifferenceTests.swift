import GitDashBinding
import Testing

@testable import ClientCache

/// What the client sends only the difference of, applied as the other interface applies it.
@MainActor
struct DifferenceTests {
    private var revision: UInt64 = 0

    private mutating func patch(_ changes: [Change], complete: Bool = false) -> Patch {
        revision += 1
        return Patch(revision: revision, complete: complete, changes: changes)
    }

    private func text(_ cache: ClientCache) -> [String] {
        cache.transcript.blocks.map { block in
            switch block {
            case .you(let text), .agent(let text), .thinking(let text), .note(let text),
                 .error(let text), .foot(let text):
                text
            case .tool(_, let name, _, _, _):
                name
            }
        }
    }

    @Test mutating func aTranscriptGrowsByWhatIsNewAndIsReplacedWhole() {
        let cache = ClientCache()
        cache.apply([patch([], complete: true)])
        cache.apply([patch([.transcript(change: .whole(path: "/r", blocks: [.you(text: "hi"), .agent(text: "He")]))])])
        #expect(text(cache) == ["hi", "He"])

        // A patch that only grows the last answer, then one that drops the oldest block.
        cache.apply([patch([.transcript(change: .grew(path: "/r", skip: 0, keep: 2, extend: "llo", added: []))])])
        #expect(text(cache) == ["hi", "Hello"])
        cache.apply([
            patch([.transcript(change: .grew(path: "/r", skip: 1, keep: 1, extend: "", added: [.note(text: "done")]))]),
        ])
        #expect(text(cache) == ["Hello", "done"])

        cache.apply([patch([.transcript(change: .whole(path: "/s", blocks: [.you(text: "new")]))])])
        #expect(cache.transcript.path == "/s")
        #expect(text(cache) == ["new"])

        // A complete patch starts again from nothing, whatever came before it.
        revision = 40
        cache.apply([patch([], complete: true)])
        #expect(text(cache).isEmpty)
    }

    @Test mutating func previewsAndFileTextChangeByPathAndByRevision() {
        let cache = ClientCache()
        func preview(_ path: String, _ phase: PreviewPhase) -> DiffPreviewView {
            DiffPreviewView(path: path, phase: phase, message: nil, count: 0, files: [], footer: nil, reading: "", none: "")
        }
        cache.apply([
            patch([
                .diffPreviews(changed: [preview("/a", .loading), preview("/b", .ready)], removed: []),
                .fileText(text: FileText(revision: 1, text: "one")),
            ], complete: true),
        ])
        cache.apply([
            patch([
                .diffPreviews(changed: [preview("/a", .ready)], removed: ["/b"]),
                .fileText(text: FileText(revision: 2, text: "two")),
            ]),
        ])
        #expect(cache.previews.keys.sorted() == ["/a"])
        #expect(cache.previews["/a"]?.phase == .ready)
        #expect(cache.fileText == FileText(revision: 2, text: "two"))

        cache.apply([patch([.fileText(text: FileText(revision: 3, text: nil))])])
        #expect(cache.fileText?.text == nil, "the file was closed")
        revision = 9
        cache.apply([patch([], complete: true)])
        #expect(cache.previews.isEmpty && cache.fileText == nil)
    }

    private func drawn(_ sha: String) -> DrawnRow {
        DrawnRow(
            sha: sha, short: sha, subject: sha, author: "", time: "", timeHint: "", head: false,
            lane: Line(lane: 0, color: 0), through: [], froms: [], tos: [], refs: [], moreRefs: [], moreHint: ""
        )
    }

    private func page(_ opening: UInt32, keep: UInt32, _ shas: [String]) -> Change {
        let words = GraphWords(whole: "", partial: "", pinned: "", empty: "", reading: "", loadAllHint: "")
        return .graph(page: GraphPage(
            opening: opening, keep: keep, rows: shas.map(drawn), lanes: 1, pinned: nil, words: words
        ))
    }

    @Test mutating func aGraphKeepsTheRowsBeforeKeepAndSaysWhereItChanged() {
        let cache = ClientCache()
        cache.apply([patch([page(1, keep: 0, ["a", "b", "c"])], complete: true)])
        let drawnAt = cache.graph?.version ?? -1
        #expect(cache.graph?.rows.map(\.sha) == ["a", "b", "c"])

        cache.apply([patch([page(1, keep: 3, ["d", "e"])])])
        #expect(cache.graph?.rows.map(\.sha) == ["a", "b", "c", "d", "e"])
        #expect(cache.graph?.firstRowChanged(since: drawnAt) == 3, "rows were only added")

        // A rewrite from the second row, seen by a reader that missed the page before it.
        cache.apply([patch([page(1, keep: 1, ["x"])])])
        #expect(cache.graph?.rows.map(\.sha) == ["a", "x"])
        #expect(cache.graph?.firstRowChanged(since: drawnAt) == 1)
        #expect(cache.graph?.firstRowChanged(since: cache.graph?.version ?? 0) == 2, "nothing since")

        // Another opening replaces the graph whatever `keep` says.
        cache.apply([patch([page(2, keep: 1, ["z"])])])
        #expect(cache.graph?.rows.map(\.sha) == ["z"])
        #expect(cache.graph?.firstRowChanged(since: drawnAt) == 0)
        cache.apply([patch([.graph(page: nil)])])
        #expect(cache.graph == nil)
    }
}
