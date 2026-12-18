import SwiftUI

/// A real button that opens a card: after a short hover, on keyboard press, or on click; it
/// closes when the pointer leaves, on Escape, or on a second click.
struct HoverCard<Label: View, Card: View>: View {
    let help: String
    /// Called each time the card opens, so what it shows can be asked for.
    var onShow: (() -> Void)?
    @ViewBuilder let label: () -> Label
    @ViewBuilder let card: () -> Card
    @State private var hovering = false
    @State private var shown = false

    var body: some View {
        Button {
            shown.toggle()
        } label: {
            label().contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        // The popover is the pointer help. A native tooltip would cover its contents.
        .accessibilityLabel(help)
        .onHover { inside in
            hovering = inside
            if inside {
                Task {
                    try? await Task.sleep(for: .milliseconds(350))
                    if hovering { shown = true }
                }
            }
        }
        .onChange(of: shown) { _, now in if now { onShow?() } }
        .popover(isPresented: $shown, arrowEdge: .bottom) {
            card()
                .foregroundStyle(Look.text1)
                .accessibilityIdentifier("shell.hover-card")
                .zoomed()
                .preferredColorScheme(.dark)
        }
    }
}

/// A repository preview's heading and rows. The card sets its width and the bar spans it.
struct PreviewShell<Content: View>: View {
    let glyph: Glyph?
    let title: String
    var count: Int64?
    var loading = false
    let width: CGFloat
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 7) {
                if let glyph { Icon(glyph, 13) }
                Text(title).font(Look.font(12, .semibold))
                if let count {
                    Text(String(count)).font(Look.mono(11, .medium)).foregroundStyle(Look.text2)
                }
                if loading {
                    Spacer(minLength: 0)
                    ProgressView().controlSize(.mini)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Look.sunken.opacity(0.45))
            .overlay(alignment: .bottom) { Rectangle().fill(Look.borderSoft).frame(height: 1) }
            content()
        }
        .frame(width: width, alignment: .leading)
        .textSelection(.enabled)
    }
}

/// A line of a card's sunken bands (`.change-preview-message`, `-more`, `-footer`): grey words at
/// 11 points, ruled off from what is above.
struct PreviewNote: View {
    let text: String
    var tint = Look.text2
    var sunken = false
    var indent: CGFloat = 10

    var body: some View {
        Text(text)
            .font(Look.font(11))
            .lineSpacing(2)
            .foregroundStyle(tint)
            .padding(.vertical, 9)
            .padding(.leading, indent)
            .padding(.trailing, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(sunken ? Look.sunken.opacity(0.45) : .clear)
            .overlay(alignment: .top) { Rectangle().fill(Look.borderSoft).frame(height: 1) }
    }
}

/// Lays out as many whole items as fit and leaves the rest out, so it gives way before what
/// stands beside it has to.
struct FittingStrip: SwiftUI.Layout {
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let height = sizes.map(\.height).max() ?? 0
        guard let limit = proposal.width else {
            let full = sizes.reduce(0) { $0 + $1.width } + spacing * CGFloat(max(0, sizes.count - 1))
            return CGSize(width: full, height: height)
        }
        return CGSize(width: fitted(sizes, limit: limit).width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let shown = fitted(sizes, limit: bounds.width).count
        var x = bounds.minX
        for (index, subview) in subviews.enumerated() {
            if index < shown {
                subview.place(at: CGPoint(x: x, y: bounds.midY), anchor: .leading, proposal: .unspecified)
                x += sizes[index].width + spacing
            } else {
                subview.place(at: CGPoint(x: -10_000, y: bounds.midY), anchor: .leading, proposal: .zero)
            }
        }
    }

    private func fitted(_ sizes: [CGSize], limit: CGFloat) -> (count: Int, width: CGFloat) {
        var width: CGFloat = 0
        for (index, size) in sizes.enumerated() {
            let next = width + (index == 0 ? 0 : spacing) + size.width
            if next > limit + 0.5 { return (index, width) }
            width = next
        }
        return (sizes.count, width)
    }
}
