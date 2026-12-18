import AppKit
import SwiftTerm

/// SwiftTerm's view with the things the app needs of it: it reports its first real size so
/// that the session can be attached with it, takes Escape from Details, and uses the dark palette.
final class EmbeddedTerminalView: TerminalView, DetailsKeyboardOwner {
    var onLayout: (() -> Void)?

    override func layout() {
        super.layout()
        onLayout?()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    /// Escape inside a shell is the shell's, and vim's: it goes to the process and closes nothing.
    func handleEscape() -> Bool {
        keyDown(with: Self.escapeEvent(in: window))
        return true
    }

    /// Dark terminal palette aligned with the window's canvas, with the accent for the cursor.
    func applyColors() {
        nativeBackgroundColor = NSColor(srgbRed: 0x11 / 255, green: 0x11 / 255, blue: 0x13 / 255, alpha: 1)
        nativeForegroundColor = NSColor(srgbRed: 0xf0 / 255, green: 0xf0 / 255, blue: 0xf2 / 255, alpha: 1)
        caretColor = .controlAccentColor
        selectedTextBackgroundColor = NSColor.controlAccentColor.withAlphaComponent(0.35)
    }

    fileprivate static func escapeEvent(in window: NSWindow?) -> NSEvent {
        NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window?.windowNumber ?? 0, context: nil, characters: "\u{1b}",
            charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53
        ) ?? NSEvent()
    }
}

/// AppKit offers a key-down to the key equivalent of every view before the first responder's own
/// handling, so a sheet's Cancel button (Escape) wins over a terminal whatever the view order. The
/// terminal's `performKeyEquivalent` cannot be overridden, so one monitor for the whole app hands a
/// bare Escape to the focused terminal first and swallows it.
@MainActor
enum EscapeGuard {
    private static var monitor: Any?

    static func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            claim(event) ? nil : event
        }
    }

    static func claim(_ event: NSEvent) -> Bool {
        guard event.keyCode == 53,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty,
              !event.isARepeat,
              let terminal = event.window?.firstResponder as? EmbeddedTerminalView
        else { return false }
        terminal.keyDown(with: event)
        return true
    }
}
