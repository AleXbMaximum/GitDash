import GitDashBinding
import ClientCache
import SwiftUI

/// The row's own buttons: each verb's icon and count over its word, and Details in a frame.
struct RowActions: View {
    let path: String
    let generation: UInt32
    let actions: Actions
    let window: WindowActions
    var compact = false
    var rowHovered = false
    /// A card's narrower rail: three 38-point verbs and a 40-point Details, 166 in all.
    var card = false

    private var idle: Bool { window.cache.idle }

    var body: some View {
        HStack(spacing: 4) {
            if let exit = actions.exit {
                StateExitButton(exit: exit, compact: compact, width: card ? 122 : 140) { press(exit.kind) }
                    .disabled(!idle)
                    .accessibilityIdentifier(Self.surface(of: exit.kind))
            } else if let transfer = actions.transfer {
                verb("Sync", .arrowDownUp, transfer.sync, tint: nil, count: nil) { .sync(generation: generation, path: path) }
                    .accessibilityIdentifier("sync.row.sync")
                verb("Push", .arrowUp, transfer.push, tint: Look.blue, count: Look.blue) { .push(generation: generation, path: path) }
                    .accessibilityIdentifier("sync.row.push")
                verb(
                    "Pull", .arrowDown, transfer.pull,
                    tint: transfer.pull.count > 0 ? Look.orange : nil, count: Look.orange
                ) { .pull(generation: generation, path: path) }
                    .accessibilityIdentifier("sync.row.pull")
            }
            Button { window.send(.details(.openDetails(path: path))) } label: {
                ActionFace(glyph: .panelsTopLeft, title: "Details", compact: compact)
            }
            .buttonStyle(RowActionStyle(framed: true, card: card))
            .help(actions.detailsHelp)
            .accessibilityLabel("Details")
            .accessibilityIdentifier("list.row.details")
        }
    }

    private func verb(
        _ title: String,
        _ glyph: Glyph,
        _ verb: Verb,
        tint: Color?,
        count: Color?,
        intent: () -> RemoteSyncIntent
    ) -> some View {
        let send = intent()
        return Button {
            window.send(.remoteSync(send))
        } label: {
            ActionFace(
                glyph: glyph,
                title: title,
                compact: compact,
                count: verb.count > 0 ? count.map { (verb.count, $0) } : nil
            )
        }
        .buttonStyle(RowActionStyle(tint: tint, quiet: verb.quiet && !rowHovered, card: card))
        .disabled(!verb.available || !idle)
        .help(verb.help)
        .accessibilityLabel(title)
    }

    private func press(_ kind: ExitKind) {
        switch kind {
        case .publishProject: window.send(.publishing(.openPublishProject(path: path)))
        case .resolve: window.send(.remoteSync(.resolve(path: path)))
        case .publishBranch: window.send(.branch(.askPublishBranch(path: path)))
        case .trust: window.send(.trust(.askTrust(path: path)))
        }
    }

    private static func surface(of kind: ExitKind) -> String {
        switch kind {
        case .resolve: "sync.row.resolve"
        case .publishProject: "publishing.exit.publish-project"
        case .publishBranch: "publishing.exit.publish-branch"
        case .trust: "trust.exit.button"
        }
    }
}

/// A verb's two lines: the icon and its count, then the word. A compact row draws the icon alone.
private struct ActionFace: View {
    let glyph: Glyph
    let title: String
    let compact: Bool
    var count: (Int64, Color)?

    var body: some View {
        VStack(spacing: 1) {
            HStack(spacing: 3) {
                Icon(glyph, 15)
                    .modifier(GlyphTone())
                if let count {
                    Text(count.0, format: .number)
                        .font(Look.font(11, .semibold))
                        .monospacedDigit()
                        .foregroundStyle(count.1)
                        .lineLimit(1)
                        .fixedSize()
                }
            }
            .frame(height: 16)
            if !compact {
                Text(title).font(Look.font(10, .medium)).lineLimit(1)
            }
        }
    }
}

/// The glyph of a verb with nothing known to do steps back to the faintest tier.
private struct GlyphTone: ViewModifier {
    @Environment(\.rowActionQuiet) private var quiet

    func body(content: Content) -> some View {
        if quiet { content.foregroundStyle(Look.text3) } else { content }
    }
}

private extension EnvironmentValues {
    @Entry var rowActionQuiet = false
}

/// `.action`: bare until hovered, 44 points wide, so the rail's columns line up down the list.
private struct RowActionStyle: ButtonStyle {
    var tint: Color?
    var quiet = false
    var framed = false
    var card = false

    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration, style: self)
    }

    private struct Drawn: View {
        let configuration: Configuration
        let style: RowActionStyle
        @Environment(\.isEnabled) private var enabled
        @State private var hovered = false

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: style.framed && style.card ? 0 : Look.radiusCompact)
            configuration.label
                .environment(\.rowActionQuiet, style.quiet && !hovered && enabled)
                .foregroundStyle(!enabled ? Look.text3 : style.tint ?? (hovered ? Look.text1 : Look.text2))
                .padding(.vertical, style.card ? 0 : style.framed ? 1 : 2)
                .frame(width: style.card ? (style.framed ? 40 : 38) : (style.framed ? 46 : 44), height: style.card ? 30 : nil)
                .background(shape.fill(
                    !enabled ? .clear : configuration.isPressed ? Look.glassPressed : hovered ? Look.glassHover : .clear
                ))
                .overlay {
                    if style.framed && style.card {
                        Rectangle().fill(Look.borderSoft).frame(width: 1).frame(maxWidth: .infinity, alignment: .leading)
                    } else if style.framed {
                        shape.strokeBorder(Look.border, lineWidth: 1)
                    }
                }
                .contentShape(shape)
                .onHover { hovered = $0 }
        }
    }
}

/// What replaces the three transfer verbs when a state leaves one way out: as wide as they are,
/// so Details stays in its column.
private struct StateExitButton: View {
    let exit: StateExit
    let compact: Bool
    let width: CGFloat
    let press: () -> Void

    var body: some View {
        Button(action: press) {
            VStack(spacing: 1) {
                HStack(spacing: 4) {
                    Icon(glyph, 13)
                    Text(exit.title).font(Look.font(11, .semibold))
                    if let ahead = exit.ahead {
                        Text("↑\(ahead)").monospacedDigit().modifier(ExitCount(color: Look.diffBlue))
                    }
                    if let behind = exit.behind {
                        Text("↓\(behind)").monospacedDigit().modifier(ExitCount(color: Look.diffOrange))
                    }
                }
                .font(Look.font(11, .semibold))
                if !compact {
                    Text(exit.solution).font(Look.font(10)).modifier(ExitCount(color: Look.text2))
                }
            }
            .lineLimit(1)
        }
        .buttonStyle(ExitStyle())
        .frame(width: width)
        .help(exit.help)
        .accessibilityLabel(exit.help)
    }

    private var glyph: Glyph {
        switch exit.kind {
        case .resolve: .arrowDownUp
        case .publishBranch, .publishProject: .arrowUp
        case .trust: .shieldCheck
        }
    }
}

/// Under the pointer the exit fills with the accent, and its quieter words take the label's colour.
private struct ExitCount: ViewModifier {
    let color: Color
    @Environment(\.exitLit) private var lit

    func body(content: Content) -> some View {
        content.foregroundStyle(lit ? Look.onAccent : color)
    }
}

private extension EnvironmentValues {
    @Entry var exitLit = false
}

private struct ExitStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration)
    }

    private struct Drawn: View {
        let configuration: Configuration
        @Environment(\.isEnabled) private var enabled
        @State private var hovered = false

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: Look.radiusCompact)
            let lit = enabled && (hovered || configuration.isPressed)
            configuration.label
                .environment(\.exitLit, lit)
                .foregroundStyle(!enabled ? Look.text2 : lit ? Look.onAccent : Look.text1)
                .padding(.vertical, 3)
                .padding(.horizontal, 5)
                .frame(maxWidth: .infinity)
                .background(shape.fill(
                    !enabled ? Look.sunken
                        : configuration.isPressed ? Look.accentPressed
                        : hovered ? Look.accentHover : Look.accentSoft
                ))
                .overlay(shape.strokeBorder(
                    !enabled ? Look.borderStrong : hovered ? Look.accent : Look.borderSoft, lineWidth: 1
                ))
                .contentShape(shape)
                .onHover { hovered = $0 }
        }
    }
}
