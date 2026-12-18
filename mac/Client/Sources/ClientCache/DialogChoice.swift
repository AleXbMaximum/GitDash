/// One answer for each time a dialog asks. The client asks again under the same number when an
/// answer came before it was free and was not taken; that new attempt may be answered once more.
/// Closing always goes through: after a refused answer Cancel must still work.
public struct DialogAnswers {
    private var answered: (number: UInt32, attempt: UInt32)?

    public init() {}

    /// Whether this answer is the first for its attempt, and if so, records it.
    public mutating func take(number: UInt32, attempt: UInt32) -> Bool {
        if let answered, answered.number == number, answered.attempt == attempt { return false }
        answered = (number, attempt)
        return true
    }

    /// Whether an answer to this attempt has gone out, so closing the sheet says nothing more.
    public func gave(number: UInt32, attempt: UInt32) -> Bool {
        answered.map { $0.number == number && $0.attempt == attempt } ?? false
    }
}
