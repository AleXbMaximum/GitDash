import Observation
import SwiftUI

/// How large the interface is drawn, as a browser zooms a page: text and controls grow and the
/// layout reflows in what is left. It starts at actual size on every launch.
@Observable
final class Zoom {
    static let shared = Zoom()
    static let actual = 100
    private static let steps = 50...300

    private(set) var percent = Zoom.actual

    var scale: CGFloat { CGFloat(percent) / 100 }

    /// `limit` is the largest scale the screen has room for.
    func change(by step: Int, limit: CGFloat) {
        percent = min(max(percent + step, Self.steps.lowerBound), Self.most(limit))
    }

    func reset() {
        percent = Self.actual
    }

    func canGrow(limit: CGFloat) -> Bool { percent < Self.most(limit) }
    var canShrink: Bool { percent > Self.steps.lowerBound }

    private static func most(_ limit: CGFloat) -> Int {
        min(steps.upperBound, max(actual, Int(limit * 10) * 10))
    }
}

/// Lays its view out in a space as much smaller as the view is drawn larger. A view whose condition
/// fails brings nothing to lay out, as a row's does once its repository is gone.
private struct ScaledLayout: SwiftUI.Layout {
    let scale: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let view = subviews.first else { return .zero }
        let size = view.sizeThatFits(unscaled(proposal))
        return CGSize(width: size.width * scale, height: size.height * scale)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(
            at: bounds.origin, anchor: .topLeading, proposal: unscaled(ProposedViewSize(bounds.size))
        )
    }

    private func unscaled(_ proposal: ProposedViewSize) -> ProposedViewSize {
        ProposedViewSize(width: proposal.width.map { $0 / scale }, height: proposal.height.map { $0 / scale })
    }
}

/// A view at the window's zoom. It goes at the root of each window, sheet and popover.
struct Zoomed<Content: View>: View {
    let content: Content

    var body: some View { content.drawn(at: Zoom.shared.scale) }
}

extension View {
    func zoomed() -> some View { Zoomed(content: self) }

    /// Takes a SwiftUI `List` out of the zoom it stands in, for rows that are each `zoomed()`. Like
    /// any table (see `HostingCell`), one drawn at a scale answers clicks in the wrong places.
    func unzoomed() -> some View { drawn(at: 1 / Zoom.shared.scale) }

    fileprivate func drawn(at scale: CGFloat) -> some View {
        ScaledLayout(scale: scale) { scaleEffect(scale, anchor: .topLeading) }
    }
}
