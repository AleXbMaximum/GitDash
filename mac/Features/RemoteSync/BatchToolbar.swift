import GitDashBinding
import ClientCache
import SwiftUI

/// The selection, or the progress of what runs, and what a batch does.
struct BatchToolbar: View {
    let listing: ListingView
    let operations: OperationsView?
    let idle: Bool
    let actions: WindowActions

    var body: some View {
        let batch = listing.batch
        HStack(spacing: 10) {
            if let progress = operations?.progress {
                if let bar = progress.bar {
                    ProgressView(value: Double(bar.done), total: Double(max(bar.total, 1)))
                        .frame(width: 140)
                }
                Text(progress.text).font(Look.font(13)).foregroundStyle(Look.text1).monospacedDigit().lineLimit(1)
                Color.clear.frame(width: 0, height: 0)
                    .accessibilityIdentifier(
                        operations?.workflow == nil ? "list.batch.progress" : "sync.batch.workflow-status"
                    )
                Button(progress.stop.label, role: .destructive) {
                    actions.send(.operations(.cancelOperation))
                }
                .buttonStyle(LinkButtonStyle(danger: true))
                .lineLimit(1)
                .fixedSize()
                .disabled(!progress.stop.available)
                .help(progress.stop.help)
                .accessibilityIdentifier(
                    operations?.workflow == nil ? "sync.batch.stop" : "sync.batch.workflow-stop"
                )
                Text(progress.announcement)
                    .accessibilityHidden(false)
                    .frame(width: 0, height: 0)
                    .clipped()
                    .accessibilityIdentifier("list.batch.announcement")
            } else {
                Text(batch.selection)
                    .font(Look.font(13))
                    .foregroundStyle(Look.text1)
                    .monospacedDigit()
                    .lineLimit(1)
                    .frame(minWidth: 88, maxWidth: 112, alignment: .leading)
                    .help(batch.selection)
                    .accessibilityIdentifier("list.batch.selection-count")
                Button("Select all") {
                    actions.send(.filter(.selectVisible(on: true)))
                }
                .buttonStyle(LinkButtonStyle())
                .help(batch.selectAllHelp)
                .accessibilityIdentifier("list.batch.select-all")
                Button("Select none") {
                    actions.send(.filter(.selectVisible(on: false)))
                }
                .buttonStyle(LinkButtonStyle())
                .help(batch.selectNoneHelp)
                .accessibilityIdentifier("list.batch.select-none")
            }
            Spacer(minLength: 8)
            // Progress and Stop describe a running batch completely; its verbs wait out of sight.
            if operations?.progress == nil {
                rail(batch)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 3)
        .frame(minHeight: 40)
        .band(.top)
    }

    private func rail(_ batch: BatchBar) -> some View {
        GlassEffectContainer(spacing: 4) {
            HStack(spacing: 4) {
                AutoStash(on: batch.autoStash, help: batch.autoStashHelp) {
                    actions.send(.remoteSync(.setAutoStash(on: $0)))
                }
                .disabled(!idle)
                .frame(width: 120, alignment: .leading)
                .accessibilityIdentifier("sync.batch.auto-stash")
                button(batch.fetch, .cloudDownload) {
                    actions.send(.remoteSync(.fetchSelection(generation: listing.batchGeneration)))
                }
                .frame(width: 104)
                .accessibilityIdentifier("list.batch.fetch")
                button(batch.push, .arrowUp) {
                    actions.send(.remoteSync(.batch(command: .push, generation: listing.batchGeneration)))
                }
                .frame(width: 104)
                .accessibilityIdentifier("sync.batch.push")
                button(batch.sync, .arrowDownUp) {
                    actions.send(.remoteSync(.batch(command: .saveOrSync, generation: listing.batchGeneration)))
                }
                .frame(width: 104)
                .accessibilityIdentifier("sync.batch.sync")
                button(batch.pull, .arrowDown, primary: true) {
                    actions.send(.remoteSync(.batch(command: .pull, generation: listing.batchGeneration)))
                }
                .frame(width: 96)
                .accessibilityIdentifier("sync.batch.pull")
            }
        }
    }

    private func button(
        _ spec: BatchButton,
        _ glyph: Glyph,
        primary: Bool = false,
        run: @escaping () -> Void
    ) -> some View {
        Button(action: run) {
            Icon(glyph, 13)
            Text(spec.label).truncationMode(.tail)
        }
        .buttonStyle(CommandButtonStyle(kind: primary ? .primary : .plain, fill: true))
        .disabled(!spec.available || !idle)
        .help(spec.help)
    }
}

/// Stash before a batch and restore after: orange while on, because it changes what a batch does.
private struct AutoStash: View {
    let on: Bool
    let help: String
    let set: (Bool) -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button { set(!on) } label: {
            HStack(spacing: 6) {
                ZStack {
                    RoundedRectangle(cornerRadius: Look.radiusXS)
                        .fill(on && enabled ? Look.accentFill : .clear)
                    RoundedRectangle(cornerRadius: Look.radiusXS)
                        .strokeBorder(on && enabled ? .clear : enabled ? Look.text3 : Look.borderSoft, lineWidth: 1)
                    if on {
                        Icon(.check, 12).foregroundStyle(enabled ? Look.onAccent : Look.text3)
                    }
                }
                .frame(width: 16, height: 16)
                Icon(.archive, 13)
                Text("Auto stash").font(Look.font(13)).lineLimit(1)
            }
            .foregroundStyle(!enabled ? Look.text3 : on ? Look.orange : Look.text2)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityRepresentation {
            Toggle("Auto stash", isOn: Binding(get: { on }, set: { set($0) }))
        }
        .padding(.horizontal, 6)
        .frame(minHeight: 28)
        .help(help)
    }
}
