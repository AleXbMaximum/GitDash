import GitDashBinding
import SwiftUI

/// What a discard left that Undo can still restore. Drawn only when there is a recovery, or the
/// list is being read or could not be.
struct RecoveryInventory: View {
    let context: DetailsContext

    var body: some View {
        if let view = context.cache.workingTree?.recoveries,
           !view.recoveries.isEmpty || view.phase == .loading || view.phase == .error {
            let busy = !context.cache.idle || (context.cache.workingTree?.busy ?? false)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text("Discard recoveries").font(.subheadline.weight(.semibold))
                    if !view.recoveries.isEmpty {
                        Text(String(view.recoveries.count)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if view.phase == .loading {
                        ProgressView().controlSize(.small)
                            .accessibilityIdentifier("changes.recoveries-loading")
                    }
                    if view.phase == .error {
                        Button("Retry") { context.act.send(.workingTree(.loadDiscardRecoveries)) }
                            .buttonStyle(.link)
                            .disabled(busy)
                            .accessibilityIdentifier("changes.recoveries-retry")
                    }
                }
                if let error = view.error {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("changes.recoveries-error")
                }
                if !view.recoveries.isEmpty {
                    ScrollView {
                        VStack(spacing: 6) {
                            ForEach(view.recoveries, id: \.recoveryId) { recovery in
                                RecoveryCard(context: context, recovery: recovery, busy: busy)
                            }
                        }
                    }
                    .frame(maxHeight: 190)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Discard recoveries")
            .accessibilityIdentifier("changes.recoveries")
            Divider()
        }
    }
}

private struct RecoveryCard: View {
    let context: DetailsContext
    let recovery: RecoveryView
    let busy: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            RecoveryDetails(recovery: recovery)
            HStack {
                Button("Undo…") {
                    context.act.send(.workingTree(.undoDiscard(recoveryId: recovery.recoveryId)))
                }
                .disabled(busy || !recovery.sealed)
                .help(recovery.undoHelp)
                .accessibilityIdentifier("changes.recovery-undo")
                Button(role: .destructive) {
                    context.act.send(.workingTree(.forgetDiscardRecovery(recoveryId: recovery.recoveryId)))
                } label: {
                    ActionLabel(text: "Forget…", danger: true)
                }
                .disabled(busy)
                .help(recovery.forgetHelp)
                .accessibilityIdentifier("changes.recovery-forget")
                Spacer()
            }
            .controlSize(.small)
        }
        .padding(8)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 6))
    }
}

/// One recovery's identity: its id, when it was made, the commit it was made on, whether Undo can
/// trust it, and the paths it holds. A discard dialog shows the same card.
struct RecoveryDetails: View {
    let recovery: RecoveryView

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text("Recovery").foregroundStyle(.secondary)
                Text(recovery.recoveryId).font(.caption.monospaced()).textSelection(.enabled)
                Spacer(minLength: 0)
            }
            HStack(spacing: 8) {
                Text("Created \(created)").font(.caption)
                HStack(spacing: 3) {
                    Text("HEAD").foregroundStyle(.secondary)
                    if let short = recovery.headShort {
                        Text(short).monospaced().help(recovery.head ?? "")
                    } else {
                        Text(recovery.headMissing).foregroundStyle(.secondary)
                    }
                }
                .font(.caption)
            }
            Text(recovery.seal)
                .font(.caption)
                .foregroundStyle(recovery.sealed ? Color.green : Color.orange)
            DisclosureGroup {
                VStack(alignment: .leading, spacing: 1) {
                    ForEach(recovery.paths, id: \.self) { path in
                        Text(path).font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            } label: {
                Text("Paths \(recovery.paths.count)").font(.caption)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("changes.recovery-details")
    }

    /// In the reader's own clock, as Rust leaves the time to be shown.
    private var created: String {
        guard let milliseconds = recovery.createdAtMs else { return recovery.createdUnknown }
        return Date(timeIntervalSince1970: Double(milliseconds) / 1000)
            .formatted(date: .abbreviated, time: .shortened)
    }
}
