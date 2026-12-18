import ClientCache
import GitDashBinding
import SwiftUI

/// The wide pane's Graph tab: the commits of the open repository as lanes, with the expanded
/// commit under its row and the menus of each commit and ref.
struct GraphPane: View {
    let context: DetailsContext

    var body: some View {
        let graph = context.cache.graph
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text("Commit graph").font(.headline)
                if let graph {
                    Text(String(graph.rows.count)).foregroundStyle(.secondary).monospacedDigit()
                    Text(context.details.graph.complete ? graph.words.whole : graph.words.partial)
                        .foregroundStyle(.secondary)
                        .font(.caption)
                        .lineLimit(1)
                }
                Spacer()
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            Divider()
            ZStack {
                GraphTable(context: context)
                if let graph {
                    if graph.rows.isEmpty, graph.pinned == nil, !context.details.graph.growing {
                        Text(graph.words.empty)
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("history.graph.empty")
                    }
                } else {
                    ProgressView().controlSize(.small)
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("history.graph.pane")
    }
}
