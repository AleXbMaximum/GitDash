import GitDashBinding

/// The drawn graph of the repository open in Details, grown by difference: a page carries only the
/// rows after the `keep` it names, so the rows before stay the objects the table already drew.
public struct CommitGraph: Equatable, Sendable {
    public private(set) var opening: UInt32
    public private(set) var rows: [DrawnRow]
    public private(set) var lanes: UInt32
    public private(set) var pinned: DrawnRow?
    public private(set) var words: GraphWords
    /// Goes up with every page, and never goes back, so a reader can say which it has drawn.
    public private(set) var version: Int
    /// The row each page since this opening began first changed, by the version that brought it.
    private var firstChanged: [(version: Int, row: Int)]

    init(first page: GraphPage, version: Int) {
        opening = page.opening
        rows = page.rows
        lanes = page.lanes
        pinned = page.pinned
        words = page.words
        self.version = version
        firstChanged = [(version, 0)]
    }

    mutating func apply(_ page: GraphPage, version: Int) {
        if page.opening != opening {
            self = CommitGraph(first: page, version: version)
            return
        }
        let keep = min(Int(page.keep), rows.count)
        rows.removeSubrange(keep...)
        rows.append(contentsOf: page.rows)
        lanes = page.lanes
        pinned = page.pinned
        words = page.words
        self.version = version
        firstChanged.append((version, keep))
    }

    /// The first row that is not the one a reader drew at `version`, which is `rows.count` when only
    /// rows were added past the last one.
    public func firstRowChanged(since version: Int) -> Int {
        firstChanged.filter { $0.version > version }.map(\.row).min() ?? rows.count
    }

    public static func == (left: CommitGraph, right: CommitGraph) -> Bool {
        left.opening == right.opening && left.version == right.version
    }
}
