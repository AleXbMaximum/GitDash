import GitDashBinding
import SwiftUI

/// The regions and, under them, the dock. The dock takes its height from the client and gives
/// back what is left to the regions.
struct DetailsBody: View {
    let context: DetailsContext

    var body: some View {
        GeometryReader { geometry in
            VStack(spacing: 0) {
                regions
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if context.details.dock.open {
                    DetailsDock(context: context, available: geometry.size.height)
                        .id(context.details.number)
                }
            }
        }
    }

    @ViewBuilder private var regions: some View {
        if context.cache.openChanges != nil {
            DetailsRegions(context: context)
                .id(context.details.number)
        } else if let error = context.details.error {
            Placeholder(glyph: .triangleAlert, tint: Look.orange, title: "Couldn't load", detail: error) {
                Button("Retry") { context.send(.reloadDetails) }
                    .buttonStyle(CommandButtonStyle())
                    .accessibilityIdentifier("detail.load-error-retry")
            }
            .accessibilityIdentifier("detail.load-error")
        } else {
            VStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Loading repository…").font(Look.font(12)).foregroundStyle(Look.text2)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("detail.loading")
        }
    }
}
