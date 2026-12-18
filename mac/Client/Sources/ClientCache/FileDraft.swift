import GitDashBinding

/// The text being typed into the open file, ahead of what the client last sent back.
///
/// The client keeps the whole buffer and is told of every change but does not echo it: a body of up
/// to a megabyte would otherwise cross twice per keystroke. So the cache keeps what was typed, and
/// the client's own text wins whenever it replaces the buffer (a new `revision`). Kept in the cache
/// and not in the view, the unsaved text is still shown when the editor is drawn again.
public struct FileDraft: Equatable, Sendable {
    private var revision: UInt32?
    private var typed = ""

    public init() {}

    public func shown(_ file: FileText?) -> String {
        guard let file else { return "" }
        return revision == file.revision ? typed : (file.text ?? "")
    }

    public mutating func edit(_ text: String, over file: FileText) {
        revision = file.revision
        typed = text
    }
}
