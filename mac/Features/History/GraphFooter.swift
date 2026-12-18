import GitDashBinding
import SwiftUI

/// Under the last row, while there is more history: that it is being read, or the two ways to ask.
struct GraphFooter: View {
    let growing: Bool
    let words: GraphWords
    let grow: (Bool) -> Void

    var body: some View {
        HStack(spacing: 16) {
            if growing {
                ProgressView().controlSize(.small)
                Text(words.reading)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("history.graph.growing")
            } else {
                Button("Load more") { grow(false) }
                    .accessibilityIdentifier("history.graph.load-more")
                Button("Load all") { grow(true) }
                    .help(words.loadAllHint)
                    .accessibilityIdentifier("history.graph.load-all")
            }
        }
        .buttonStyle(.link)
        .frame(maxWidth: .infinity, minHeight: 40)
    }
}

/// Between a pinned HEAD and the loaded history.
struct PinNote: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.caption)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 4)
            .background(.quaternary.opacity(0.4))
            .accessibilityIdentifier("history.graph.head-pin")
    }
}
