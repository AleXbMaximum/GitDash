import GitDashBinding
import SwiftUI

/// Two columns under the banner of a stopped operation. The left column picks which files (the
/// working tree's changes, a stash, a work tree); the wide pane shows what was picked, or the
/// history instead.
struct DetailsRegions: View {
    let context: DetailsContext

    /// The left column's share of the width.
    private static let leftShare: CGFloat = 0.42
    private static let leftRange: ClosedRange<CGFloat> = 260...380

    var body: some View {
        VStack(spacing: 0) {
            RecoveryBanner(context: context)
            GeometryReader { geometry in
                let left = min(max(geometry.size.width * Self.leftShare, Self.leftRange.lowerBound), Self.leftRange.upperBound)
                HStack(spacing: 0) {
                    leftColumn.frame(width: left)
                    Rectangle().fill(Look.borderSoft).frame(width: 1)
                    rightColumn
                        .background(Look.glassInset)
                }
            }
        }
    }

    private var leftColumn: some View {
        let details = context.details
        return VStack(spacing: 0) {
            Tabs(choices: details.frame.sources.map {
                .init(id: $0.id, title: $0.title, chosen: details.source == $0.id, help: $0.shortcut)
            }) { context.send(.showSource(source: $0)) }
            .accessibilityLabel("Detail source")
            .accessibilityIdentifier("detail.source-tabs")
            switch details.source {
            case .changes:
                ChangesPane(context: context)
                CommitBox(context: context)
            case .stash:
                StashPane(context: context)
            case .worktrees:
                WorktreePane(context: context)
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private var rightColumn: some View {
        let details = context.details
        return VStack(spacing: 0) {
            Tabs(choices: details.frame.tabs.map {
                .init(id: $0.id, title: $0.title, chosen: details.tab == $0.id, help: $0.shortcut)
            }) { context.send(.showTab(tab: $0)) }
            .accessibilityLabel("Detail view")
            .accessibilityIdentifier("detail.view-tabs")
            switch details.tab {
            case .content:
                if details.source == .stash && details.stash == nil {
                    StashPrompt(context: context)
                } else {
                    ContentPane(context: context)
                }
            case .graph:
                GraphPane(context: context)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
}

/// A column's choices across its whole width (`.segmented-full`).
private struct Tabs<ID: Hashable>: View {
    let choices: [Segmented<ID>.Choice]
    let choose: (ID) -> Void

    var body: some View {
        Segmented(choices: choices, height: Look.controlHeight, radius: Look.radiusControl, fill: true, choose: choose)
            .accessibilityElement(children: .contain)
            .padding(.vertical, 6)
            .padding(.horizontal, 8)
    }
}
