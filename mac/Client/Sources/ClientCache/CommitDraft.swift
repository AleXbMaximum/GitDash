/// The commit message being written. It belongs to one opening of Details and to the commits made
/// since, so it survives a switch to the Stash or Work trees source, and is empty again after a
/// commit goes through or another repository is opened.
public struct CommitDraft: Equatable, Sendable {
    public var message = ""
    private var opening: UInt32?
    private var committed: UInt32?

    public init() {}

    /// Call with what is drawn; the message is dropped when either number has moved.
    public mutating func follow(opening: UInt32, committed: UInt32) {
        guard self.opening != opening || self.committed != committed else { return }
        self.opening = opening
        self.committed = committed
        message = ""
    }
}
