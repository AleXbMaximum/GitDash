import GitDashBinding

/// One repository's transcript as the client has told it. Only what is new crosses: a change drops
/// blocks from the front, keeps some, lengthens the last one kept and adds the rest.
public struct Transcript: Equatable, Sendable {
    public private(set) var path = ""
    public private(set) var blocks: [Shown] = []

    public init() {}

    public mutating func apply(_ change: TranscriptChange) {
        switch change {
        case .whole(let path, let blocks):
            self.path = path
            self.blocks = blocks
        case .grew(let path, let skip, let keep, let extend, let added):
            precondition(path == self.path, "a transcript of \(path) grew from one of \(self.path)")
            let start = Int(skip)
            let end = start + Int(keep)
            precondition(end <= blocks.count, "a transcript change keeps blocks it never had")
            var kept = Array(blocks[start..<end])
            if !extend.isEmpty {
                guard let last = kept.last, let longer = last.extended(by: extend) else {
                    preconditionFailure("a transcript change extends a block that has no text")
                }
                kept[kept.count - 1] = longer
            }
            blocks = kept + added
        }
    }
}

extension Shown {
    /// The same block with more text, where it is one whose text grows as it streams.
    func extended(by text: String) -> Shown? {
        switch self {
        case .agent(let current): .agent(text: current + text)
        case .thinking(let current): .thinking(text: current + text)
        case .you, .tool, .note, .error, .foot: nil
        }
    }
}
