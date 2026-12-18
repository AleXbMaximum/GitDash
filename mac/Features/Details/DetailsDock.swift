import GitDashBinding
import SwiftUI

/// The dock's frame: its drag handle and the room for the pane of the open tab. Its tabs are in
/// the footer, so the dock is the handle and the pane and nothing else.
struct DetailsDock: View {
    let context: DetailsContext
    /// The height the regions and the dock share.
    let available: CGFloat

    /// Where a drag began, and the height shown while the client's own value is on its way back.
    @State private var anchor: Anchor?
    @State private var shown: CGFloat?
    @State private var gripHovered = false
    @FocusState private var gripFocused: Bool

    private static let minimum: CGFloat = 120
    private static let maximumShare: CGFloat = 0.85
    private static let keyStep: CGFloat = 16

    private struct Anchor {
        let pointer: CGFloat
        let height: CGFloat
    }

    private var maximum: CGFloat { max(Self.minimum, (available * Self.maximumShare).rounded()) }
    private var height: CGFloat { min(maximum, shown ?? CGFloat(context.details.dock.height)) }

    var body: some View {
        VStack(spacing: 0) {
            grip
            Group {
                switch context.details.dock.tab {
                case .agent: AgentDock(context: context)
                case .term: TerminalDock(context: context)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(height: height)
        .background(Look.glassInset)
    }

    private var grip: some View {
        let lit = gripHovered || gripFocused || anchor != nil
        return ZStack {
            Rectangle().fill(Look.borderSoft).frame(height: 1).frame(maxHeight: .infinity, alignment: .top)
            Capsule()
                .fill(lit ? Look.accent : Look.borderStrong)
                .frame(width: lit ? 52 : 40, height: 3)
                .animation(.easeOut(duration: 0.12), value: lit)
        }
        .frame(height: 10)
        .contentShape(Rectangle())
        .onHover { gripHovered = $0 }
        .pointerStyle(.rowResize)
        .gesture(
            DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { drag in
                    let start = anchor ?? Anchor(pointer: drag.startLocation.y, height: height)
                    anchor = start
                    resize(to: start.height - (drag.location.y - start.pointer))
                }
                .onEnded { _ in anchor = nil }
        )
        .onChange(of: context.details.dock.height) { _, now in
            if anchor == nil, shown == CGFloat(now) { shown = nil }
        }
        .focusable()
        .focusEffectDisabled()
        .focused($gripFocused)
        .onKeyPress(.upArrow) { resize(to: height + Self.keyStep); return .handled }
        .onKeyPress(.downArrow) { resize(to: height - Self.keyStep); return .handled }
        .onKeyPress(.home) { resize(to: Self.minimum); return .handled }
        .onKeyPress(.end) { resize(to: maximum); return .handled }
        .accessibilityElement()
        .accessibilityLabel("Resize the dock")
        .accessibilityValue(Text(Int(height), format: .number))
        .accessibilityAdjustableAction { direction in
            if direction == .increment { resize(to: height + Self.keyStep) }
            if direction == .decrement { resize(to: height - Self.keyStep) }
        }
        .accessibilityIdentifier("detail.dock-grip")
    }

    private func resize(to wanted: CGFloat) {
        let clamped = min(maximum, max(Self.minimum, wanted)).rounded()
        shown = clamped
        context.send(.setDockHeight(height: UInt32(clamped)))
    }
}
