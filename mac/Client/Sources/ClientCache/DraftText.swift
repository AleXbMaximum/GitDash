import Foundation

/// A secret typed into a field that is still open. It lives only in the view that holds the field:
/// `take` hands it over once and empties the field in the same step, so a rejected token does not
/// stay in memory for the life of the sheet. Nothing here prints, logs or describes the text.
public struct TokenEntry {
    public var text = ""

    public init() {}

    public var canSend: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    /// The text to send, or nothing when there is none worth sending. The field is empty after.
    public mutating func take() -> String? {
        guard canSend else { return nil }
        let typed = text
        text = ""
        return typed
    }
}

extension TokenEntry: CustomStringConvertible, CustomDebugStringConvertible {
    public var description: String { "TokenEntry(\(text.isEmpty ? "empty" : "filled"))" }
    public var debugDescription: String { description }
}

/// A line typed into a draft the client keeps. What is typed shows at once; the client's copy
/// arrives a moment later, and only one that was not typed here (an owner filled in by a check of
/// the account) replaces the text. A copy that echoes something typed is dropped, with everything
/// typed before it, so a slow echo never undoes a newer keystroke.
public struct EchoedText {
    public private(set) var text: String
    private var unanswered: [String] = []

    public init(_ text: String = "") {
        self.text = text
    }

    /// The user changed the field. Whether the change is new, and so to be sent.
    public mutating func typed(_ value: String) -> Bool {
        guard value != text else { return false }
        text = value
        unanswered.append(value)
        return true
    }

    /// The client's copy of the line.
    public mutating func arrived(_ value: String) {
        if let echoed = unanswered.firstIndex(of: value) {
            unanswered.removeFirst(echoed + 1)
        } else {
            text = value
        }
    }
}
