import GitDashBinding
import SwiftUI

/// Which repository, which branch, how far from its remote, and when that was last checked.
struct DetailsHeader: View {
    let context: DetailsContext

    var body: some View {
        let frame = context.details.frame
        VStack(alignment: .leading, spacing: 4) {
            GlassEffectContainer(spacing: 8) {
                HStack(spacing: 8) {
                    stepButtons
                    Text(frame.title)
                        .font(Look.font(14, .semibold))
                        .lineLimit(1)
                        .layoutPriority(2)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("detail.header.title")
                    if let row = context.cache.repositories[context.path]?.row {
                        BranchMenu(row: row, actions: context.actions, framed: true)
                            .layoutPriority(3)
                    }
                    if let ahead = frame.ahead {
                        Pill(tint: Look.blue) { Text(ahead).monospacedDigit() }
                            .accessibilityIdentifier("detail.header.ahead")
                    }
                    if let behind = frame.behind {
                        Pill(tint: Look.orange) { Text(behind).monospacedDigit() }
                            .accessibilityIdentifier("detail.header.behind")
                    }
                    if let readOnly = frame.readOnly {
                        Pill(tint: Look.text2) { Text(readOnly.text) }
                            .help(readOnly.help)
                            .accessibilityIdentifier("detail.header.read-only")
                    }
                    Spacer(minLength: 8)
                    Text(frame.remote)
                        .font(Look.mono(11))
                        .foregroundStyle(Look.text2)
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .help(frame.remoteHelp)
                        .accessibilityIdentifier("detail.header.remote-line")
                }
            }
            Text(context.path)
                .font(Look.mono(11))
                .foregroundStyle(Look.text2)
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)
                .help(context.path)
                .accessibilityIdentifier("detail.header.path")
        }
        .padding(EdgeInsets(top: 10, leading: 16, bottom: 8, trailing: 16))
        .band(.bottom)
    }

    private var stepButtons: some View {
        HStack(spacing: 4) {
            stepButton(context.details.previous, glyph: .chevronUp, label: "Previous repository")
                .accessibilityIdentifier("detail.header.previous")
            stepButton(context.details.next, glyph: .chevronDown, label: "Next repository")
                .accessibilityIdentifier("detail.header.next")
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Step repository")
    }

    private func stepButton(_ step: Step, glyph: Glyph, label: String) -> some View {
        Button {
            if let path = step.path { context.leave(to: path) }
        } label: {
            Icon(glyph, 14)
        }
        .buttonStyle(IconButtonStyle(glass: true))
        .disabled(step.path == nil)
        .help(step.help)
        .accessibilityLabel(label)
    }
}
