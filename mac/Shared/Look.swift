import AppKit
import SwiftUI

/// Dim the blurred desktop once, underneath all text and controls.
struct WindowGlassBackdrop: View {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        if reduceTransparency || contrast == .increased {
            Look.window
        } else {
            DesktopMaterial()
                .overlay(Color.black.opacity(0.56))
        }
    }
}

private struct DesktopMaterial: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .hudWindow
        view.blendingMode = .behindWindow
        // Keep the material when a sheet or another window takes focus.
        view.state = .active
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}

/// GitDash's dark-only macOS 27.3 visual language: native materials and Liquid Glass controls
/// paired with the original compact layout, with zero synthetic glow effects.
enum Look {
    // Surfaces (calibrated to native macOS dark graphite so Liquid Glass edges stay refined)
    static let window = tone(0x1A1A1D)
    static let content = tone(0x1E1E22)
    static let raised = tone(0x252529)
    static let sunken = tone(0x161619)
    static let control = tone(0x2C2C31)
    static let controlHover = tone(0x35353B)
    static let controlPressed = tone(0x22364A)
    static let controlBoundary = tone(0x6E6E75)

    // Keep the same backdrop visible through cards, chrome and reading panes.
    static let glassRaised = Color.white.opacity(0.035)
    static let glassInset = Color.black.opacity(0.16)
    static let glassHover = Color.white.opacity(0.07)
    static let glassPressed = Color.white.opacity(0.12)
    static let segmentTrack = Color.white.opacity(0.06)
    static let segmentThumb = Color.white.opacity(0.16)

    // Text
    static let text1 = tone(0xF5F5F7)
    static let text2 = tone(0xD2D2D9, more: 0xE4E4EA)
    static let text3 = tone(0xC0C0CA, more: 0xCDCDD6)
    static let onAccent = tone(0xFFFFFF)

    // Lines
    static let border = line(0.14, more: 0.38)
    static let borderSoft = line(0.09, more: 0.26)
    static let borderStrong = line(0.24, more: 0.56)

    // Accent
    static let accent = tone(0x0A84FF)
    static let accentText = tone(0x64AEFF)
    static let accentFill = tone(0x0A68CC)
    static let accentHover = tone(0x1374DB)
    static let accentPressed = tone(0x0859B0)
    static let accentSoft = tone(0x0A84FF, alpha: 0.16)
    static let danger = tone(0xFF6961)
    static let dangerFill = tone(0xB92B32)

    // Named colours
    static let blue = tone(0x64A8FF)
    static let orange = tone(0xFFB44C)
    static let green = tone(0x44D270)
    static let red = tone(0xFF6B66)
    static let purple = tone(0xC28AFF)
    static let teal = tone(0x4DDBD0)
    static let indigo = tone(0x9B8CFF)
    static let pink = tone(0xFF74B7)
    static let brown = tone(0xD5A65C)
    static let mint = tone(0x54D6A5)
    static let cyan = tone(0x55C9FF)

    // What a diff adds, changes, renames and removes
    static let diffBlue = tone(0x60A5FA)
    static let diffGreen = tone(0x4ADE80)
    static let diffOrange = tone(0xFBBF24)
    static let diffRed = tone(0xF87171)

    // Sizes (original layout geometry)
    static let radiusXS: CGFloat = 4
    static let radiusCompact: CGFloat = 6
    static let radiusControl: CGFloat = 7
    static let radiusPopover: CGFloat = 12
    static let controlHeight: CGFloat = 28
    static let controlHeightSmall: CGFloat = 24

    /// The separators between the window's bands: one device pixel.
    static var hairline: CGFloat { 1 / max(1, NSScreen.main?.backingScaleFactor ?? 2) }

    /// The system face at a size in points.
    static func font(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        .system(size: size, weight: weight)
    }

    /// Paths, branch names and the counts beside them.
    static func mono(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        .system(size: size, weight: weight, design: .monospaced)
    }

    /// `color` laid over the raised dark surface at `amount`, as a badge's ground.
    static func wash(_ color: Color, _ amount: CGFloat) -> Color {
        Color(nsColor: NSColor(name: nil) { _ in
            let dark = NSAppearance(named: .darkAqua)
            var mixed = NSColor.clear
            dark?.performAsCurrentDrawingAppearance {
                let top = NSColor(color).usingColorSpace(.sRGB) ?? .gray
                let ground = NSColor(raised).usingColorSpace(.sRGB) ?? .gray
                mixed = ground.blended(withFraction: amount, of: top) ?? ground
            }
            return mixed
        })
    }

    /// An account's colour, by the palette index the client chose.
    static func owner(_ index: UInt32) -> Color {
        let palette = [blue, purple, pink, teal, indigo, brown, mint, cyan]
        return palette[Int(index) % palette.count]
    }

    private static func tone(_ dark: UInt32, more: UInt32? = nil, alpha: CGFloat = 1) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            let hex = highContrast(appearance) ? (more ?? dark) : dark
            return rgb(hex, alpha)
        })
    }

    /// A dark-mode hairline is pale neutral text at a low opacity.
    private static func line(_ dark: CGFloat, more: CGFloat) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            highContrast(appearance) ? rgb(0xF5F5F7, more) : rgb(0xEBEBF5, dark)
        })
    }

    private static func highContrast(_ appearance: NSAppearance) -> Bool {
        if NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast { return true }
        return appearance.bestMatch(from: [.darkAqua, .accessibilityHighContrastDarkAqua])
            == .accessibilityHighContrastDarkAqua
    }

    private static func rgb(_ hex: UInt32, _ alpha: CGFloat) -> NSColor {
        NSColor(
            srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: alpha
        )
    }
}

/// One of the interface's line icons, from `Icons.xcassets` (written by `mac/scripts/icons.mjs`).
enum Glyph: String {
    case archive, check, cloud, ellipsis, eye, file, folder, folders, globe, inbox, layers, lock, pin
    case plus, save, search, settings, terminal
    case arrowDown = "arrow-down"
    case arrowDownUp = "arrow-down-up"
    case arrowLeft = "arrow-left"
    case arrowUp = "arrow-up"
    case badgeCheck = "badge-check"
    case chevronDown = "chevron-down"
    case chevronRight = "chevron-right"
    case chevronUp = "chevron-up"
    case circleMinus = "circle-minus"
    case circlePlus = "circle-plus"
    case circleX = "circle-x"
    case cloudDownload = "cloud-download"
    case codeXml = "code-xml"
    case externalLink = "external-link"
    case eyeOff = "eye-off"
    case folderPlus = "folder-plus"
    case gitBranch = "git-branch"
    case gitCommit = "git-commit-horizontal"
    case layoutGrid = "layout-grid"
    case listFilter = "list-filter"
    case panelsTopLeft = "panels-top-left"
    case rotateCw = "rotate-cw"
    case shieldCheck = "shield-check"
    case textAlignStart = "text-align-start"
    case triangleAlert = "triangle-alert"
}

struct Icon: View {
    let glyph: Glyph
    let size: CGFloat

    init(_ glyph: Glyph, _ size: CGFloat) {
        self.glyph = glyph
        self.size = size
    }

    var body: some View {
        Image(glyph.rawValue)
            .renderingMode(.template)
            .resizable()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

// MARK: Controls

/// Native macOS 27.3 Liquid Glass capsule command button at the original control dimensions.
struct CommandButtonStyle: ButtonStyle {
    enum Kind { case plain, primary, danger }
    var kind = Kind.plain
    var height = Look.controlHeight
    var radius = Look.radiusControl
    var padding: CGFloat = 10
    /// Fills the width it is given, as a button of a fixed-width rail does.
    var fill = false
    /// Kept for call-site clarity; macOS 27.3 native command buttons use capsule geometry.
    var pill = true
    /// Tint colour for non-neutral plain actions.
    var tint: Color?

    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration, style: self)
    }

    private struct Drawn: View {
        let configuration: Configuration
        let style: CommandButtonStyle
        @Environment(\.isEnabled) private var enabled
        @Environment(\.colorSchemeContrast) private var contrast

        var body: some View {
            let label = HStack(spacing: 5) { configuration.label }
                .font(Look.font(12, .medium))
                .lineLimit(1)
                .padding(.horizontal, style.padding)
                .frame(maxWidth: style.fill ? .infinity : nil, minHeight: style.height)
                .foregroundStyle(!enabled ? Look.text3 : style.kind == .plain ? style.tint ?? Look.text1 : Look.onAccent)

            if enabled {
                label
                    .glassEffect(activeGlass, in: Capsule())
                    .overlay {
                        if contrast == .increased {
                            Capsule().strokeBorder(Look.borderStrong, lineWidth: 1)
                        }
                    }
                    .contentShape(Capsule())
            } else {
                label
                    .background(Capsule().fill(Color.white.opacity(0.04)))
                    .overlay(Capsule().strokeBorder(Look.borderSoft, lineWidth: 0.75))
                    .contentShape(Capsule())
            }
        }

        private var activeGlass: Glass {
            switch style.kind {
            case .plain:
                return .regular.interactive()
            case .primary:
                return .regular.tint(Look.accentFill).interactive()
            case .danger:
                return .regular.tint(Look.dangerFill).interactive()
            }
        }
    }
}

/// An icon button: native circular Liquid Glass in toolbars, or a quiet borderless target elsewhere.
struct IconButtonStyle: ButtonStyle {
    var side = Look.controlHeightSmall
    var radius = Look.radiusControl
    var on = false
    /// The colour at rest, when it is not the second text tier.
    var tint: Color?
    /// Uses native circular Liquid Glass for top-level toolbar controls.
    var glass = false

    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration, style: self)
    }

    private struct Drawn: View {
        let configuration: Configuration
        let style: IconButtonStyle
        @Environment(\.isEnabled) private var enabled
        @State private var hovered = false

        var body: some View {
            let icon = configuration.label
                .frame(width: style.side, height: style.side)
                .foregroundStyle(
                    !enabled ? Look.text3
                        : style.on ? Look.accent
                        : style.tint ?? (hovered ? Look.text1 : Look.text2)
                )

            if style.glass && enabled {
                icon
                    .glassEffect(.regular.interactive(), in: Circle())
                    .contentShape(Circle())
                    .onHover { hovered = $0 }
            } else if style.glass {
                icon
                    .background(Circle().fill(Color.white.opacity(0.04)))
                    .contentShape(Circle())
            } else {
                let shape = RoundedRectangle(cornerRadius: style.radius, style: .continuous)
                icon
                    .background(shape.fill(
                        configuration.isPressed && enabled ? Look.glassPressed
                            : hovered && enabled ? Look.glassHover : .clear
                    ))
                    .contentShape(Rectangle())
                    .onHover { hovered = $0 }
            }
        }
    }
}

/// Words that act: Select all, Select none.
struct LinkButtonStyle: ButtonStyle {
    var danger = false

    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration, danger: danger)
    }

    private struct Drawn: View {
        let configuration: Configuration
        let danger: Bool
        @Environment(\.isEnabled) private var enabled
        @State private var hovered = false

        var body: some View {
            configuration.label
                .font(Look.font(12, .medium))
                .lineLimit(1)
                .foregroundStyle(
                    !enabled ? Look.text3 : danger ? Look.danger : hovered ? Look.accentHover : Look.accentText
                )
                .underline(hovered && enabled && !danger)
                .contentShape(Rectangle())
                .onHover { hovered = $0 }
        }
    }
}

/// A filter pill: clean macOS capsule selection without neon glow.
struct FilterChipStyle: ButtonStyle {
    let on: Bool
    var dim = false
    /// Avoid drawing a second pill when the outer composite workspace pill draws the capsule.
    var inGlass = false

    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration, on: on, dim: dim, inGlass: inGlass)
    }

    private struct Drawn: View {
        let configuration: Configuration
        let on: Bool
        let dim: Bool
        let inGlass: Bool
        @State private var hovered = false

        var body: some View {
            let content = configuration.label
                .font(Look.font(12, on ? .medium : .regular))
                .lineLimit(1)
                .foregroundStyle(on || hovered ? Look.text1 : Look.text2)
                .padding(.vertical, 2)
                .padding(.horizontal, 8)
                .frame(minHeight: 24)

            if inGlass {
                content
                    .opacity(dim ? 0.55 : 1)
                    .contentShape(Capsule())
                    .onHover { hovered = $0 }
            } else if on {
                content
                    .glassEffect(.regular.interactive(), in: Capsule())
                    .opacity(dim ? 0.55 : 1)
                    .contentShape(Capsule())
                    .onHover { hovered = $0 }
            } else {
                content
                    .background(Capsule().fill(
                        configuration.isPressed ? Look.glassPressed
                            : hovered ? Look.glassHover : .clear
                    ))
                    .opacity(dim ? 0.55 : 1)
                    .contentShape(Capsule())
                    .onHover { hovered = $0 }
            }
        }
    }
}

/// Plain text that opens a menu or acts, with a quiet translucent hover ground.
struct QuietButtonStyle: ButtonStyle {
    var radius: CGFloat = 9

    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration, radius: radius)
    }

    private struct Drawn: View {
        let configuration: Configuration
        let radius: CGFloat
        @State private var hovered = false

        var body: some View {
            configuration.label
                .background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(
                    configuration.isPressed ? Look.glassPressed : hovered ? Look.glassHover : .clear
                ))
                .contentShape(Rectangle())
                .onHover { hovered = $0 }
        }
    }
}

/// A native Liquid Glass capsule pill that opens a menu: the branch selector in Details' header.
struct ChipButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Drawn(configuration: configuration)
    }

    private struct Drawn: View {
        let configuration: Configuration

        var body: some View {
            configuration.label
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .frame(minHeight: 22)
                .glassEffect(.regular.interactive(), in: Capsule())
                .contentShape(Capsule())
        }
    }
}

/// Native macOS segmented control look: recessed capsule track with a neutral elevated thumb.
struct Segmented<ID: Hashable>: View {
    struct Choice {
        let id: ID
        let title: String
        let chosen: Bool
        var help = ""
    }

    let choices: [Choice]
    var height: CGFloat = 26
    var radius = Look.radiusCompact
    /// Shares the width it is given equally among its choices.
    var fill = false
    let choose: (ID) -> Void
    @Environment(\.isEnabled) private var enabled
    @Namespace private var selection

    var body: some View {
        let content = HStack(spacing: 0) {
            ForEach(Array(choices.enumerated()), id: \.offset) { index, choice in
                if index > 0 && !choice.chosen && !choices[index - 1].chosen {
                    Rectangle().fill(Look.borderSoft).frame(width: 1).padding(.vertical, 5)
                }
                Button { choose(choice.id) } label: {
                    Segment(
                        title: choice.title,
                        chosen: choice.chosen,
                        enabled: enabled,
                        fill: fill,
                        capsule: !fill,
                        radius: max(4, radius - 2),
                        namespace: selection
                    )
                }
                .buttonStyle(.plain)
                .help(choice.help)
                .accessibilityAddTraits(choice.chosen ? .isSelected : [])
            }
        }
        .padding(2)
        .frame(maxWidth: fill ? .infinity : nil)
        .frame(height: height)
        .animation(.spring(duration: 0.2, bounce: 0), value: choices.firstIndex(where: \.chosen))
        .fixedSize(horizontal: !fill, vertical: false)

        if fill {
            let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
            content
                .background(shape.fill(Look.segmentTrack))
                .overlay(shape.strokeBorder(Look.borderSoft, lineWidth: 0.75))
        } else {
            content
                .background(Capsule().fill(Look.segmentTrack))
                .overlay(Capsule().strokeBorder(Look.borderSoft, lineWidth: 0.75))
        }
    }

    private struct Segment: View {
        let title: String
        let chosen: Bool
        let enabled: Bool
        let fill: Bool
        let capsule: Bool
        let radius: CGFloat
        let namespace: Namespace.ID
        @State private var hovered = false

        var body: some View {
            Text(title)
                .font(Look.font(12, chosen ? .medium : .regular))
                .lineLimit(1)
                .foregroundStyle(!enabled ? Look.text3 : chosen || hovered ? Look.text1 : Look.text2)
                .padding(.horizontal, 10)
                .frame(maxWidth: fill ? .infinity : nil, maxHeight: .infinity)
                .background {
                    if capsule {
                        thumb(in: Capsule())
                    } else {
                        thumb(in: RoundedRectangle(cornerRadius: radius, style: .continuous))
                    }
                }
                .contentShape(Rectangle())
                .onHover { hovered = $0 }
        }

        @ViewBuilder
        private func thumb<S: InsettableShape>(in shape: S) -> some View {
            if chosen {
                shape
                    .fill(Look.segmentThumb)
                    .shadow(color: .black.opacity(0.28), radius: 1.5, y: 0.5)
                    .matchedGeometryEffect(id: "chosen", in: namespace)
            } else if hovered && enabled {
                shape.fill(Look.glassHover)
            }
        }
    }
}

/// A pane's heading bar: its name, a count, and what acts on the whole pane.
struct PaneTitle<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        HStack(spacing: 6) { content() }
            .font(Look.font(12))
            .lineLimit(1)
            .padding(.horizontal, 12)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
            .background(Look.raised.opacity(0.45))
            .overlay(alignment: .bottom) { Rectangle().fill(Look.borderSoft).frame(height: 1) }
    }
}

/// What a pane says when it has nothing to show: an icon, a title, a sentence and actions.
struct Placeholder<Actions: View>: View {
    var glyph: Glyph?
    var glyphSize: CGFloat = 22
    var tint = Look.text2
    let title: String
    var detail: String?
    @ViewBuilder var actions: () -> Actions

    var body: some View {
        VStack(spacing: 8) {
            if let glyph { Icon(glyph, glyphSize).foregroundStyle(tint) }
            Text(title)
                .font(Look.font(14, .semibold))
                .foregroundStyle(Look.text1)
            if let detail {
                Text(detail)
                    .font(Look.font(12))
                    .lineSpacing(3)
                    .foregroundStyle(Look.text2)
                    .frame(maxWidth: 420)
                    .textSelection(.enabled)
            }
            GlassEffectContainer(spacing: 8) {
                HStack(spacing: 8) { actions() }
            }
            .padding(.top, 4)
        }
        .multilineTextAlignment(.center)
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

extension Placeholder where Actions == EmptyView {
    init(glyph: Glyph? = nil, glyphSize: CGFloat = 22, tint: Color = Look.text2, title: String, detail: String? = nil) {
        self.init(glyph: glyph, glyphSize: glyphSize, tint: tint, title: title, detail: detail, actions: { EmptyView() })
    }
}

/// The frame of a text box that grows, with its button inside it.
struct ComposerFrame<Content: View>: View {
    let focused: Bool
    @ViewBuilder var content: () -> Content

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)
        HStack(alignment: .bottom, spacing: 6) { content() }
            .padding(EdgeInsets(top: 3, leading: 6, bottom: 3, trailing: 3))
            .frame(minHeight: 32)
            .background(shape.fill(focused ? Look.content : Look.sunken))
            .overlay(shape.strokeBorder(focused ? Look.accent.opacity(0.8) : Look.border, lineWidth: 1))
    }
}

/// Batch selection, drawn rather than native: a neutral frame with a check, so that a list of
/// mostly selected rows is not a column of the brightest colour in the window.
struct BatchCheck: View {
    enum Checked { case off, on, mixed }
    let state: Checked
    let label: String
    let toggle: (Bool) -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button { toggle(state != .on) } label: {
            ZStack {
                RoundedRectangle(cornerRadius: Look.radiusXS, style: .continuous)
                    .strokeBorder(!enabled ? Look.borderSoft : state == .off ? Look.text3 : Look.text2, lineWidth: 1)
                if state != .off {
                    Mark(mixed: state == .mixed)
                        .stroke(Look.text2, style: StrokeStyle(lineWidth: 1.7, lineCap: .round, lineJoin: .round))
                }
            }
            .frame(width: 14, height: 14)
            .padding(5)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(-5)
        .accessibilityRepresentation {
            Toggle(label, isOn: Binding(get: { state == .on }, set: { toggle($0) }))
        }
        .accessibilityValue(state == .mixed ? Text("Mixed") : Text(state == .on ? "On" : "Off"))
    }

    nonisolated private struct Mark: Shape {
        let mixed: Bool

        func path(in rect: CGRect) -> Path {
            let unit = rect.width / 14
            var path = Path()
            if mixed {
                path.move(to: CGPoint(x: 4 * unit, y: 7 * unit))
                path.addLine(to: CGPoint(x: 10 * unit, y: 7 * unit))
            } else {
                path.move(to: CGPoint(x: 3.6 * unit, y: 7.3 * unit))
                path.addLine(to: CGPoint(x: 5.8 * unit, y: 9.5 * unit))
                path.addLine(to: CGPoint(x: 10.4 * unit, y: 4.7 * unit))
            }
            return path
        }
    }
}

/// A status word on a muted tinted ground.
struct Pill<Label: View>: View {
    let tint: Color
    @ViewBuilder let label: () -> Label

    var body: some View {
        HStack(spacing: 2) { label() }
            .font(Look.font(11, .semibold))
            .lineLimit(1)
            .foregroundStyle(tint)
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .frame(minHeight: 18)
            .background(Capsule().fill(Look.wash(tint, 0.14)))
    }
}

extension View {
    /// A menu whose button is drawn by its label alone.
    func plainMenu() -> some View {
        menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize()
    }

    /// One of the window's native chrome bands, with a crisp hairline edge.
    func band(_ edge: VerticalEdge) -> some View {
        background(Look.glassRaised)
            .overlay(alignment: edge == .top ? .top : .bottom) {
                Rectangle().fill(Look.borderSoft).frame(height: Look.hairline)
            }
    }
}
