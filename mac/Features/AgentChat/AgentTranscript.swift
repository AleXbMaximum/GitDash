import GitDashBinding
import SwiftUI

/// The conversation, one block under another. It follows the answer as it is written, but only
/// while the view is already at the bottom; the blocks come built from the client.
struct AgentTranscript: View {
    let blocks: [Shown]

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                    AgentBlock(block: block)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .defaultScrollAnchor(.bottom)
        .defaultScrollAnchor(.bottom, for: .sizeChanges)
    }
}

private struct AgentBlock: View {
    let block: Shown

    var body: some View {
        switch block {
        case .you(let text):
            Text(text)
                .textSelection(.enabled)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(Color.accentColor.opacity(0.12), in: RoundedRectangle(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.accentColor.opacity(0.18)))
                .frame(maxWidth: .infinity, alignment: .trailing)
                .padding(.leading, 60)
                .accessibilityIdentifier("agent.transcript-you")
        case .agent(let text):
            Text(text)
                .lineSpacing(3)
                .textSelection(.enabled)
                .frame(maxWidth: 880, alignment: .leading)
                .accessibilityIdentifier("agent.transcript-said")
        case .thinking(let text):
            Text(text)
                .font(.callout)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .padding(.leading, 10)
                .overlay(alignment: .leading) { Rectangle().fill(.quaternary).frame(width: 2) }
                .frame(maxWidth: 880, alignment: .leading)
                .accessibilityIdentifier("agent.transcript-thought")
        case .tool(let verb, let name, let target, let state, let stateWord):
            HStack(spacing: 8) {
                Text(verb).fontWeight(.medium).help(name)
                Text(target).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(target)
                Spacer(minLength: 8)
                Text(stateWord).foregroundStyle(Self.color(of: state))
            }
            .font(.caption.monospaced())
            .frame(maxWidth: 880)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("agent.transcript-step")
        case .note(let text):
            Text(text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .frame(maxWidth: 880, alignment: .leading)
                .accessibilityIdentifier("agent.transcript-note")
        case .error(let text):
            Text(text)
                .font(.callout)
                .textSelection(.enabled)
                .padding(.vertical, 4)
                .padding(.leading, 10)
                .padding(.trailing, 6)
                .background(Color.red.opacity(0.09))
                .overlay(alignment: .leading) { Rectangle().fill(.red).frame(width: 2) }
                .frame(maxWidth: 880, alignment: .leading)
                .accessibilityIdentifier("agent.transcript-error")
        case .foot(let text):
            Text(text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: 880, alignment: .leading)
                .accessibilityIdentifier("agent.transcript-foot")
        }
    }

    private static func color(of state: ToolState) -> Color {
        switch state {
        case .running: .secondary
        case .done: .green
        case .failed: .red
        }
    }
}
