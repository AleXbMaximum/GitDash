import AppKit
import GitDashBinding

/// What a commit row asks of the table that holds it.
@MainActor
protocol CommitRowCellDelegate: AnyObject {
    func toggleCommit(_ sha: String)
    func openMenu(of row: DrawnRow, reference: RefBadge?, in cell: CommitRowCell, at point: NSPoint)
    func showMoreRefs(of row: DrawnRow, in cell: CommitRowCell, from rect: NSRect)
}

/// One commit row, drawn in one pass: lanes with Core Graphics, then ref chips, subject, time,
/// author and short hash. The table reuses these, so a graph of any length has as many as fit.
final class CommitRowCell: NSTableCellView, NSViewToolTipOwner {
    static let reuse = NSUserInterfaceItemIdentifier("CommitRowCell")

    weak var delegate: CommitRowCellDelegate?
    private(set) var row: DrawnRow?
    private var laneCount = 1
    private var open = false
    private var parts = Parts()
    /// What an assistive app is told of the chips. It asks about them after they were handed over, and
    /// nothing else holds them.
    private var chipElements: [ChipElement] = []

    private struct Chip {
        var rect: NSRect
        var badge: RefBadge?
        var text: String
    }

    private struct Parts {
        var lanes = NSRect.zero
        var chips: [Chip] = []
        var subject = NSRect.zero
        var time: NSRect?
        var author: NSRect?
        var sha = NSRect.zero
        var tips: [(rect: NSRect, text: String)] = []
    }

    private static let subjectFont = NSFont.systemFont(ofSize: 12)
    private static let detailFont = NSFont.systemFont(ofSize: 11)
    private static let shaFont = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
    private static let chipFont = NSFont.systemFont(ofSize: 10.5, weight: .medium)
    private static let chipHeight: CGFloat = 16
    private static let shaWidth: CGFloat = 58
    private static let timeWidth: CGFloat = 96
    private static let authorWidth: CGFloat = 130

    override var isFlipped: Bool { true }

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { needsDisplay = true }
    }

    override func setFrameSize(_ newSize: NSSize) {
        let wider = newSize.width != frame.width
        super.setFrameSize(newSize)
        if wider { relayout() }
    }

    func configure(row: DrawnRow, lanes: Int, open: Bool, delegate: CommitRowCellDelegate) {
        self.row = row
        self.laneCount = lanes
        self.open = open
        self.delegate = delegate
        setAccessibilityIdentifier("history.graph.row")
        relayout()
    }

    // MARK: Layout

    private func relayout() {
        guard let row else { return }
        var parts = Parts()
        let width = bounds.width
        let inset: CGFloat = 10
        let laneColumn = LaneArt.width(lanes: laneCount)
        parts.lanes = NSRect(x: inset, y: 0, width: laneColumn, height: bounds.height)

        var right = width - inset
        parts.sha = NSRect(x: right - Self.shaWidth, y: 0, width: Self.shaWidth, height: bounds.height)
        right = parts.sha.minX - 8
        let room = width - laneColumn - inset * 2
        if room > 560 {
            parts.author = NSRect(x: right - Self.authorWidth, y: 0, width: Self.authorWidth, height: bounds.height)
            right = parts.author!.minX - 8
        }
        if room > 420 {
            parts.time = NSRect(x: right - Self.timeWidth, y: 0, width: Self.timeWidth, height: bounds.height)
            right = parts.time!.minX - 8
        }

        var x = parts.lanes.maxX + 8
        let top = (bounds.height - Self.chipHeight) / 2
        func chip(_ badge: RefBadge?, text: String) {
            let label = (text as NSString).size(withAttributes: [.font: Self.chipFont]).width
            let chipWidth = min(ceil(label) + 14, 150)
            guard x + chipWidth < right - 40 else { return }
            parts.chips.append(Chip(rect: NSRect(x: x, y: top, width: chipWidth, height: Self.chipHeight), badge: badge, text: text))
            x += chipWidth + 4
        }
        for badge in row.refs { chip(badge, text: badge.label) }
        if !row.moreRefs.isEmpty { chip(nil, text: "+\(row.moreRefs.count)") }

        parts.subject = NSRect(x: x + 2, y: 0, width: max(0, right - x - 2), height: bounds.height)
        parts.tips = [(parts.subject, row.subject)]
        if let rect = parts.time { parts.tips.append((rect, row.timeHint)) }
        if let rect = parts.author { parts.tips.append((rect, row.author)) }
        for chip in parts.chips {
            parts.tips.append((chip.rect, chip.badge?.name ?? row.moreHint))
        }
        self.parts = parts
        chipElements = parts.chips.enumerated().map { index, chip in
            ChipElement(chip.rect, index: index, in: self)
                .labelled(chip.badge.map { "\($0.name) actions" } ?? row.moreHint,
                          id: chip.badge == nil ? "history.graph.more-refs" : "history.graph.ref-badge")
        }

        removeAllToolTips()
        for (index, tip) in parts.tips.enumerated() where !tip.text.isEmpty {
            addToolTip(tip.rect, owner: self, userData: UnsafeMutableRawPointer(bitPattern: index + 1))
        }
        setAccessibilityLabel(accessibilityText(row))
        needsDisplay = true
    }

    nonisolated func view(
        _ view: NSView, stringForToolTip tag: NSView.ToolTipTag, point: NSPoint,
        userData data: UnsafeMutableRawPointer?
    ) -> String {
        let index = data.map { Int(bitPattern: $0) - 1 } ?? -1
        return MainActor.assumeIsolated {
            parts.tips.indices.contains(index) ? parts.tips[index].text : ""
        }
    }

    // MARK: Drawing

    override func draw(_ dirtyRect: NSRect) {
        guard let row, let context = NSGraphicsContext.current?.cgContext else { return }
        let emphasized = backgroundStyle == .emphasized
        if open && !emphasized {
            NSColor.controlAccentColor.withAlphaComponent(0.12).setFill()
            bounds.fill()
        }
        context.saveGState()
        context.clip(to: parts.lanes.insetBy(dx: -4, dy: 0))
        LaneArt.draw(row, in: context, origin: parts.lanes.minX, height: bounds.height)
        context.restoreGState()

        let primary = emphasized ? NSColor.alternateSelectedControlTextColor : NSColor.labelColor
        let secondary = emphasized ? NSColor.alternateSelectedControlTextColor : NSColor.secondaryLabelColor

        for chip in parts.chips { draw(chip, emphasized: emphasized) }
        Self.text(row.subject, font: Self.subjectFont, color: primary, in: parts.subject)
        if let rect = parts.time { Self.text(row.time, font: Self.detailFont, color: secondary, in: rect) }
        if let rect = parts.author { Self.text(row.author, font: Self.detailFont, color: secondary, in: rect) }
        Self.text(row.short, font: Self.shaFont, color: secondary, in: parts.sha, alignment: .right)
    }

    private func draw(_ chip: Chip, emphasized: Bool) {
        let tint: NSColor
        let strong = chip.badge?.current == true
        switch chip.badge?.kind {
        case .local: tint = .systemBlue
        case .remote: tint = .systemPurple
        case .tag: tint = .systemOrange
        case nil: tint = .systemGray
        }
        let path = NSBezierPath(roundedRect: chip.rect, xRadius: 4, yRadius: 4)
        tint.withAlphaComponent(strong ? 0.38 : 0.18).setFill()
        path.fill()
        tint.withAlphaComponent(0.7).setStroke()
        path.lineWidth = 0.75
        path.stroke()
        let color = emphasized ? NSColor.alternateSelectedControlTextColor : NSColor.labelColor
        let font = strong ? NSFont.systemFont(ofSize: 10.5, weight: .semibold) : Self.chipFont
        Self.text(chip.text, font: font, color: color, in: chip.rect.insetBy(dx: 6, dy: 0), alignment: .center)
    }

    private static func text(
        _ string: String, font: NSFont, color: NSColor, in rect: NSRect, alignment: NSTextAlignment = .left
    ) {
        guard rect.width > 4, !string.isEmpty else { return }
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        style.alignment = alignment
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: style]
        let height = ceil(font.ascender - font.descender + font.leading)
        let line = NSRect(x: rect.minX, y: rect.minY + (rect.height - height) / 2, width: rect.width, height: height)
        (string as NSString).draw(in: line, withAttributes: attributes)
    }

    // MARK: Mouse

    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.control) {
            rightMouseDown(with: event)
            return
        }
        let point = convert(event.locationInWindow, from: nil)
        guard let row, let chip = parts.chips.first(where: { $0.rect.contains(point) }) else {
            super.mouseDown(with: event)
            return
        }
        press(chip, of: row)
    }

    override func rightMouseDown(with event: NSEvent) {
        guard let row else { return }
        let point = convert(event.locationInWindow, from: nil)
        let badge = parts.chips.first { $0.rect.contains(point) }?.badge
        delegate?.openMenu(of: row, reference: badge, in: self, at: point)
    }

    fileprivate func pressChip(at index: Int) {
        guard let row, parts.chips.indices.contains(index) else { return }
        press(parts.chips[index], of: row)
    }

    private func press(_ chip: Chip, of row: DrawnRow) {
        if let badge = chip.badge {
            delegate?.openMenu(of: row, reference: badge, in: self, at: NSPoint(x: chip.rect.minX, y: chip.rect.maxY + 2))
        } else {
            delegate?.showMoreRefs(of: row, in: self, from: chip.rect)
        }
    }

    /// The menu a keyboard asks for opens under the row's own corner.
    func openMenuFromKeyboard() {
        guard let row else { return }
        delegate?.openMenu(of: row, reference: nil, in: self, at: NSPoint(x: parts.subject.minX, y: bounds.maxY))
    }

    #if DEVELOPMENT_FOLDERS
    /// For the scripted session: press the row, or its first ref chip.
    func scriptedMenu(ofFirstRef: Bool) {
        guard let row else { return }
        if ofFirstRef, let chip = parts.chips.first { press(chip, of: row) } else { openMenuFromKeyboard() }
    }
    #endif

    // MARK: Accessibility

    private func accessibilityText(_ row: DrawnRow) -> String {
        [row.subject, row.short, row.author, row.time].filter { !$0.isEmpty }.joined(separator: ", ")
    }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .group }
    override func isAccessibilityExpanded() -> Bool { open }

    override func accessibilityPerformPress() -> Bool {
        guard let row else { return false }
        delegate?.toggleCommit(row.sha)
        return true
    }

    override func accessibilityPerformShowMenu() -> Bool {
        openMenuFromKeyboard()
        return true
    }

    override func accessibilityChildren() -> [Any]? { chipElements }
}

nonisolated final class ChipElement: NSAccessibilityElement {
    private weak let cell: CommitRowCell?
    private let index: Int

    init(_ rect: NSRect, index: Int, in cell: CommitRowCell) {
        self.cell = cell
        self.index = index
        super.init()
        setAccessibilityParent(cell)
        setAccessibilityFrameInParentSpace(rect)
        setAccessibilityRole(.button)
        setAccessibilityEnabled(true)
    }

    func labelled(_ label: String, id: String) -> Self {
        setAccessibilityLabel(label)
        setAccessibilityIdentifier(id)
        return self
    }

    override func accessibilityPerformPress() -> Bool {
        guard let cell else { return false }
        let index = index
        MainActor.assumeIsolated { cell.pressChip(at: index) }
        return true
    }
}
