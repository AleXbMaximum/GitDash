import AppKit

/// A view that owns the keyboard while it has focus: a terminal, a text editor. Details leaves
/// its own chords (stepping, Escape) alone while one is focused, as it does for any text field.
@MainActor
protocol DetailsKeyboardOwner: AnyObject {
    /// Escape was pressed while this view has focus. True when it took the key, so that Details
    /// stays open; a terminal sends it to its shell here.
    func handleEscape() -> Bool
}

@MainActor
enum DetailsKeyboard {
    private static var focus: NSResponder? { NSApp.keyWindow?.firstResponder }

    /// Text is being typed, so a chord that would also be a character or an editing key is the
    /// text's.
    static var typing: Bool {
        focus is NSText || focus is DetailsKeyboardOwner
    }

    /// Escape goes to the innermost thing that wants it, and only then closes Details.
    static func escapeTaken() -> Bool {
        (focus as? DetailsKeyboardOwner)?.handleEscape() ?? false
    }
}
