import AppKit
import SwiftUI

/// A reusable table cell holding one SwiftUI view. The table owns the height.
///
/// SwiftUI scales a table by its coordinates, which a hosting view inside it does not follow: its
/// buttons would answer, and be announced, where they stand at actual size. So the cell undoes the
/// table's scale and its content zooms itself.
final class HostingCell<Content: View>: NSTableCellView {
    static var identifier: NSUserInterfaceItemIdentifier { .init(String(describing: Content.self)) }
    private let hosting: NSHostingView<Zoomed<Content>>

    var content: Content {
        get { hosting.rootView.content }
        set { hosting.rootView = Zoomed(content: newValue) }
    }

    init(_ content: Content) {
        hosting = NSHostingView(rootView: Zoomed(content: content))
        hosting.sizingOptions = []
        super.init(frame: .zero)
        identifier = Self.identifier
        addSubview(hosting)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        let scale = Zoom.shared.scale
        hosting.frame = bounds
        hosting.setBoundsSize(NSSize(width: bounds.width * scale, height: bounds.height * scale))
    }
}
