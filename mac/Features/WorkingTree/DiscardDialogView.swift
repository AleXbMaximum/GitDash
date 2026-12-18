import GitDashBinding
import SwiftUI

/// A discard, Undo or Forget dialog as Rust words it. Its actions are answered by their place,
/// and none of them is the default button: a destructive question never starts from a reflexive
/// Return. The confirmation the client holds for it never reaches this view.
struct DiscardDialogView: View {
    let view: DiscardDialog
    /// Nothing else is running, so an action may start.
    let ready: Bool
    let answer: (Int) -> Void
    let cancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(view.title).font(.headline)
            if view.progress {
                progress
            } else {
                content
                buttons
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(Self.dialog(view.stage))
        .interactiveDismissDisabled(view.progress)
    }

    private var progress: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(view.message ?? "").fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("changes.discard.progress")
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let message = view.message { Text(message).fixedSize(horizontal: false, vertical: true) }
            if let recovery = view.recovery { RecoveryDetails(recovery: recovery) }
            if let summary = view.summary { Text(summary).font(.callout).foregroundStyle(.secondary) }
            if !view.paths.isEmpty { pathList }
            if let safety = view.safety {
                Text(safety).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let id = view.recoveryId {
                HStack(spacing: 4) {
                    Text("Recovery:")
                    Text(id).font(.callout.monospaced()).textSelection(.enabled)
                }
            }
            ForEach(Array(view.warnings.enumerated()), id: \.offset) { _, warning in
                Text(warning).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var pathList: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 3) {
                ForEach(Array(view.paths.enumerated()), id: \.offset) { _, line in
                    HStack(spacing: 8) {
                        Text(line.path).font(.callout.monospaced()).lineLimit(1).truncationMode(.middle)
                            .help(line.path)
                        Spacer(minLength: 4)
                        Text(line.disposition).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
        .frame(maxHeight: 180)
        .accessibilityLabel(view.pathsLabel)
    }

    /// Side by side while they fit, and one under another when a label is long.
    private var buttons: some View {
        ViewThatFits(in: .horizontal) {
            HStack { Spacer(); row }
            VStack(alignment: .trailing) { row }
        }
    }

    @ViewBuilder private var row: some View {
        Button(view.dismiss, action: cancel)
            .keyboardShortcut(.cancelAction)
            .accessibilityIdentifier("shell.dialog.confirm-dismiss")
        ForEach(Array(view.actions.enumerated()), id: \.offset) { index, action in
            Button(role: action.danger ? .destructive : nil) {
                answer(index)
            } label: {
                ActionLabel(text: action.label, danger: action.danger)
            }
            .disabled(!ready)
            .accessibilityIdentifier(Self.action(view.stage, index: index))
        }
    }

    private static func dialog(_ stage: Stage) -> String {
        switch stage {
        case .discardReview: "changes.discard.review-dialog"
        case .undoReview: "changes.discard.undo-review-dialog"
        case .progress: "changes.discard.progress"
        case .receipt: "changes.discard.receipt-dialog"
        case .forgetReview: "changes.discard.forget-dialog"
        case .forgetReceipt: "changes.discard.forgotten-dialog"
        case .error: "changes.discard.error-dialog"
        }
    }

    private static func action(_ stage: Stage, index: Int) -> String {
        switch stage {
        case .discardReview: index == 0 ? "changes.discard.omit" : "changes.discard.create"
        case .undoReview: "changes.discard.restore"
        case .receipt: "changes.discard.receipt-undo"
        case .forgetReview: "changes.discard.forget-confirm"
        case .progress, .forgetReceipt, .error: "shell.dialog.confirm-action"
        }
    }
}
