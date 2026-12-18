import AppKit
import SwiftUI

/// The open file's buffer in a TextKit 2 text view: plain monospaced text that scrolls both ways,
/// with its own undo history. It sends the whole text at each change, typed over the revision it
/// was drawn from, and takes a new text only when it differs from what it holds.
struct EditorText: NSViewRepresentable {
    let text: String
    let revision: UInt32
    let readOnly: Bool
    let label: String
    let edit: (String, UInt32) -> Void

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.drawsBackground = false
        let view = EditorTextView(usingTextLayoutManager: true)
        view.delegate = context.coordinator
        view.isRichText = false
        view.allowsUndo = true
        let font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)
        view.font = font
        // Four columns a tab, as on Windows. The system's own stops end after twelve.
        let paragraph = NSMutableParagraphStyle()
        paragraph.tabStops = []
        paragraph.defaultTabInterval = 4 * font.maximumAdvancement.width
        view.defaultParagraphStyle = paragraph
        view.typingAttributes[.paragraphStyle] = paragraph
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.isAutomaticSpellingCorrectionEnabled = false
        view.isContinuousSpellCheckingEnabled = false
        view.isHorizontallyResizable = true
        view.isVerticallyResizable = true
        view.autoresizingMask = [.width]
        view.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        view.textContainer?.widthTracksTextView = false
        view.textContainer?.size = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        view.textContainerInset = NSSize(width: 6, height: 6)
        scroll.documentView = view
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let view = scroll.documentView as? EditorTextView else { return }
        context.coordinator.parent = self
        view.isEditable = !readOnly
        view.setAccessibilityLabel(label)
        if view.string != text {
            let selection = view.selectedRange()
            context.coordinator.replacing = true
            view.string = text
            context.coordinator.replacing = false
            // The steps back lead to the text that was replaced, which may be another file's.
            context.coordinator.history.removeAllActions()
            view.setSelectedRange(NSRange(location: min(selection.location, (text as NSString).length), length: 0))
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: EditorText?
        var replacing = false
        let history = UndoManager()

        func undoManager(for view: NSTextView) -> UndoManager? { history }

        func textDidChange(_ notification: Notification) {
            guard !replacing, let view = notification.object as? NSTextView, let parent else { return }
            parent.edit(view.string, parent.revision)
        }
    }
}

/// A bare Escape hands the keyboard back, so the next one reaches whatever is around the editor.
final class EditorTextView: NSTextView {
    override func keyDown(with event: NSEvent) {
        let bare = event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty
        if event.keyCode == 53, bare, !hasMarkedText(), !event.isARepeat {
            window?.makeFirstResponder(nil)
            return
        }
        super.keyDown(with: event)
    }
}
