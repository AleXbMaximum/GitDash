import AppKit
import ClientCache
import SwiftUI

/// What a line of a patch is, by its first characters. The patch is the engine's text; this only
/// chooses how a line is drawn.
nonisolated enum DiffLineKind: Int {
    case hunk, added, removed, context

    /// `first` and `second` are the line's first two characters, `second` zero when it has one.
    init(first: unichar, second: unichar) {
        switch (first, second) {
        case (0x40, 0x40): self = .hunk
        case (0x2B, _): self = .added
        case (0x2D, _): self = .removed
        default: self = .context
        }
    }

    var background: NSColor? {
        switch self {
        case .hunk: NSColor.systemBlue.withAlphaComponent(0.12)
        case .added: NSColor.systemGreen.withAlphaComponent(0.18)
        case .removed: NSColor.systemRed.withAlphaComponent(0.18)
        case .context: nil
        }
    }

    var text: NSColor {
        self == .hunk ? .secondaryLabelColor : .labelColor
    }
}

extension NSAttributedString.Key {
    static let diffKind = NSAttributedString.Key("gitdash.diffKind")
}

/// One file's patch in a TextKit 2 text view that scrolls sideways only, so the pane around it
/// scrolls the other way. Lines are never wrapped, so the view's height is its line count times a
/// fixed line height and nothing has to be laid out to know it.
struct DiffText: NSViewRepresentable {
    let file: DiffFile

    static let font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
    static let advance = font.maximumAdvancement.width
    static let lineHeight: CGFloat = ceil(font.ascender - font.descender + font.leading) + 3
    static let padding: CGFloat = 8

    static func height(of file: DiffFile) -> CGFloat {
        CGFloat(file.lines) * lineHeight + padding
    }

    func makeNSView(context: Context) -> DiffScrollView {
        let view = DiffScrollView()
        view.show(file)
        return view
    }

    func updateNSView(_ view: DiffScrollView, context: Context) {
        if view.shown != file { view.show(file) }
    }
}

/// Passes a vertical scroll on to the pane around it.
final class DiffScrollView: NSScrollView, NSTextLayoutManagerDelegate {
    private(set) var shown: DiffFile?
    private let textView = NSTextView(usingTextLayoutManager: true)
    private var needed: CGFloat = 0

    override init(frame: NSRect) {
        super.init(frame: frame)
        hasHorizontalScroller = true
        hasVerticalScroller = false
        autohidesScrollers = true
        scrollerStyle = .overlay
        drawsBackground = false
        borderType = .noBorder
        horizontalScrollElasticity = .none
        verticalScrollElasticity = .none
        textView.isEditable = false
        textView.isSelectable = true
        textView.drawsBackground = false
        textView.isHorizontallyResizable = true
        textView.isVerticallyResizable = false
        textView.textContainerInset = .zero
        textView.textContainer?.widthTracksTextView = false
        textView.textContainer?.heightTracksTextView = false
        textView.textContainer?.lineFragmentPadding = 6
        textView.textLayoutManager?.delegate = self
        documentView = textView
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func show(_ file: DiffFile) {
        shown = file
        let text = file.text
        let styled = NSMutableAttributedString(string: text)
        let whole = NSRange(location: 0, length: styled.length)
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = DiffText.lineHeight
        paragraph.maximumLineHeight = DiffText.lineHeight
        paragraph.lineBreakMode = .byClipping
        paragraph.tabStops = []
        paragraph.defaultTabInterval = CGFloat(DiffFile.tabColumns) * DiffText.advance
        styled.addAttributes([.font: DiffText.font, .foregroundColor: NSColor.labelColor, .paragraphStyle: paragraph], range: whole)
        let source = text as NSString
        var start = 0
        while start < source.length {
            var end = 0
            var contentsEnd = 0
            source.getLineStart(nil, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: start, length: 0))
            let line = NSRange(location: start, length: end - start)
            let kind = DiffLineKind(
                first: contentsEnd > start ? source.character(at: start) : 0,
                second: contentsEnd > start + 1 ? source.character(at: start + 1) : 0
            )
            if kind != .context {
                styled.addAttributes([.diffKind: kind.rawValue, .foregroundColor: kind.text], range: line)
            }
            start = end
        }
        textView.textContentStorage?.textStorage?.setAttributedString(styled)
        needed = CGFloat(file.widest) * DiffText.advance + 12
        textView.setAccessibilityLabel(file.file)
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let width = max(contentSize.width, needed)
        let height = max(contentSize.height, CGFloat(shown?.lines ?? 0) * DiffText.lineHeight + DiffText.padding)
        textView.textContainer?.size = NSSize(width: width, height: CGFloat.greatestFiniteMagnitude)
        textView.frame = NSRect(x: 0, y: 0, width: width, height: height)
    }

    override func scrollWheel(with event: NSEvent) {
        if abs(event.scrollingDeltaY) > abs(event.scrollingDeltaX) {
            nextResponder?.scrollWheel(with: event)
        } else {
            super.scrollWheel(with: event)
        }
    }

    func textLayoutManager(
        _ manager: NSTextLayoutManager, textLayoutFragmentFor location: any NSTextLocation, in element: NSTextElement
    ) -> NSTextLayoutFragment {
        let fragment = LineFragment(textElement: element, range: element.elementRange)
        if let paragraph = element as? NSTextParagraph, paragraph.attributedString.length > 0,
           let raw = paragraph.attributedString.attribute(.diffKind, at: 0, effectiveRange: nil) as? Int {
            fragment.kind = DiffLineKind(rawValue: raw) ?? .context
        }
        return fragment
    }
}

/// A line that fills the whole width of the view behind its text, as a changed line does.
private final nonisolated class LineFragment: NSTextLayoutFragment {
    nonisolated(unsafe) var kind = DiffLineKind.context

    private var width: CGFloat { textLayoutManager?.textContainer?.size.width ?? 0 }

    override var renderingSurfaceBounds: CGRect {
        kind == .context ? super.renderingSurfaceBounds
            : super.renderingSurfaceBounds.union(CGRect(x: 0, y: 0, width: width, height: layoutFragmentFrame.height))
    }

    override func draw(at point: CGPoint, in context: CGContext) {
        if let color = kind.background {
            context.setFillColor(color.cgColor)
            context.fill(CGRect(x: point.x, y: point.y, width: width, height: layoutFragmentFrame.height))
        }
        super.draw(at: point, in: context)
    }
}
