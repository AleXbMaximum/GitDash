import AppKit
import SwiftUI

/// The prompt field: plain text that grows with what is typed up to a few lines, then scrolls.
/// An AppKit text view because it is the one that takes an input method's marked text, and because
/// Details asks the focused view whether it wants Escape (`DetailsKeyboardOwner`).
struct ComposerTextView: NSViewRepresentable {
    @Binding var text: String
    /// Whether a turn is running, which makes Escape stop it.
    let streaming: Bool
    let label: String
    let onStop: () -> Void

    static let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    static let maximumLines: CGFloat = 8

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let view = ComposerField()
        view.delegate = context.coordinator
        view.font = Self.font
        view.isRichText = false
        view.allowsUndo = true
        view.drawsBackground = false
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.textContainerInset = NSSize(width: 0, height: 4)
        view.textContainer?.lineFragmentPadding = 0
        view.isVerticallyResizable = true
        view.isHorizontallyResizable = false
        view.autoresizingMask = [.width]
        view.textContainer?.widthTracksTextView = true
        view.setAccessibilityLabel(label)
        view.setAccessibilityIdentifier("agent.composer")
        view.string = text

        let scroll = NSScrollView()
        scroll.documentView = view
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        context.coordinator.field = view
        view.takeFocusWhenShown()
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.parent = self
        guard let view = context.coordinator.field else { return }
        view.streaming = streaming
        view.onStop = onStop
        view.onClear = { [binding = $text] in binding.wrappedValue = "" }
        view.setAccessibilityLabel(label)
        // A character being composed is the input method's until it is committed.
        if view.string != text, !view.hasMarkedText() {
            view.string = text
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView scroll: NSScrollView, context: Context) -> CGSize? {
        guard let view = context.coordinator.field,
              let container = view.textContainer,
              let layout = view.layoutManager
        else { return nil }
        let width = proposal.width ?? 400
        container.containerSize = NSSize(width: width, height: .greatestFiniteMagnitude)
        layout.ensureLayout(for: container)
        let line = layout.defaultLineHeight(for: Self.font)
        let inset = view.textContainerInset.height * 2
        let wanted = layout.usedRect(for: container).height + inset
        let least = line + inset
        let most = line * Self.maximumLines + inset
        return CGSize(width: width, height: min(max(wanted, least), most))
    }

    final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: ComposerTextView
        weak var field: ComposerField?

        init(_ parent: ComposerTextView) {
            self.parent = parent
        }

        func textDidChange(_ notification: Notification) {
            guard let view = notification.object as? NSTextView, parent.text != view.string else { return }
            parent.text = view.string
        }
    }
}

/// The text view itself. It owns Escape while it has focus: a turn that is running stops, a
/// draft that is not empty is cleared, and only otherwise does Details close.
final class ComposerField: NSTextView, DetailsKeyboardOwner {
    var streaming = false
    var onStop: () -> Void = {}
    var onClear: () -> Void = {}

    func handleEscape() -> Bool {
        if hasMarkedText() {
            inputContext?.discardMarkedText()
            return true
        }
        if streaming {
            onStop()
            return true
        }
        if !string.isEmpty {
            onClear()
            return true
        }
        return false
    }

    /// The field is where the tab's user goes first.
    func takeFocusWhenShown() {
        DispatchQueue.main.async { [weak self] in
            guard let self, let window, !(window.firstResponder is NSText) else { return }
            window.makeFirstResponder(self)
        }
    }
}
