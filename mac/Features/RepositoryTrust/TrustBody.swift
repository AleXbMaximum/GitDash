import GitDashBinding
import SwiftUI

/// What trusting a folder would do, said before it is done: why Git refuses it, the one line the
/// grant adds to the user's own git config, and the way back. The question is the client's, and
/// so is whether the grant can be offered at all.
struct TrustBody: View {
    let question: TrustQuestion
    let ready: Bool
    let answer: () -> Void
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(question.title).font(.headline)
            PhraseText(phrase: question.refusal).fixedSize(horizontal: false, vertical: true)
            if let grant = question.grant {
                PhraseText(phrase: grant.reach).fixedSize(horizontal: false, vertical: true)
                Text(grant.command)
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 6))
                PhraseText(phrase: grant.undo)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            } else if let error = question.error {
                Text(error).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button(question.dismiss, action: close)
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("shell.dialog.confirm-dismiss")
                if let action = question.action {
                    Button(action, action: answer)
                        .keyboardShortcut(.defaultAction)
                        .disabled(!ready)
                        .accessibilityIdentifier("trust.dialog-confirm")
                }
            }
        }
    }
}
