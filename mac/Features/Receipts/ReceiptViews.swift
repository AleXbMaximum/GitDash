import GitDashBinding
import SwiftUI

/// The glyph of how the last operation on a row went.
struct ReceiptMark: View {
    let tone: Tone

    var body: some View {
        Image(systemName: symbol)
            .font(.caption)
            .foregroundStyle(color)
            .accessibilityHidden(true)
            .accessibilityIdentifier("receipts.status-mark")
    }

    private var symbol: String {
        switch tone {
        case .ok: "checkmark"
        case .neutral: "equal"
        case .warning: "exclamationmark"
        case .failed: "xmark"
        }
    }

    var color: Color {
        switch tone {
        case .ok: .green
        case .neutral: .secondary
        case .warning: .orange
        case .failed: .red
        }
    }
}

/// The receipt's one line; where git said more, it opens the receipt.
struct ReceiptLine: View {
    let receipt: Receipt
    /// Where each suggested act leads from this surface. An act it has no door for is not offered.
    var signIn: (() -> Void)?
    var resolve: (() -> Void)?
    var openStash: (() -> Void)?
    @State private var reading = false

    var body: some View {
        let color = ReceiptMark(tone: receipt.tone).color
        if receipt.gitSays == nil && receipt.advice == nil {
            Text(receipt.message)
                .font(.caption)
                .foregroundStyle(color)
                .help(receipt.message)
                .accessibilityIdentifier("receipts.result-label")
        } else {
            Button {
                reading = true
            } label: {
                HStack(spacing: 2) {
                    Text(receipt.message)
                    Image(systemName: "ellipsis").accessibilityHidden(true)
                }
                .font(.caption)
                .foregroundStyle(color)
            }
            .buttonStyle(.plain)
            .help(receipt.help)
            .accessibilityIdentifier("receipts.result-more")
            .sheet(isPresented: $reading) {
                ReceiptSheet(receipt: receipt, signIn: signIn, resolve: resolve, openStash: openStash) {
                    reading = false
                }
                .zoomed()
                .preferredColorScheme(.dark)
            }
        }
    }
}

/// What git said, with its advice. The act a receipt may suggest is offered only where the place
/// that shows it can carry it out.
struct ReceiptSheet: View {
    let receipt: Receipt
    let signIn: (() -> Void)?
    let resolve: (() -> Void)?
    let openStash: (() -> Void)?
    let close: () -> Void

    private var door: (() -> Void)? {
        guard let suggested = receipt.act else { return nil }
        switch suggested.act {
        case .signIn: return signIn
        case .resolve: return resolve
        case .openStash: return openStash
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(receipt.message).font(.headline)
            if let advice = receipt.advice { Text(advice) }
            if let said = receipt.gitSays {
                Text("What git said").font(.subheadline).foregroundStyle(.secondary)
                ScrollView {
                    Text(said)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 260)
            }
            HStack {
                Spacer()
                Button("Close", action: close)
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("receipts.dialog-close")
                if let suggested = receipt.act, let door {
                    Button(suggested.label) {
                        close()
                        door()
                    }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("receipts.dialog-act")
                }
            }
        }
        .padding(20)
        .frame(width: 520)
        .accessibilityIdentifier("receipts.dialog")
    }
}
