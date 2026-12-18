import GitDashBinding
import SwiftUI

/// The banner of a stopped merge, rebase, cherry-pick or revert, above both columns. It draws
/// nothing when nothing is stopped. A button asks for confirmation; what continuing, skipping or
/// aborting runs is the client's, and so is the sentence that says it.
struct RecoveryBanner: View {
    let context: DetailsContext

    var body: some View {
        if let recovery = stopped {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
                    .accessibilityHidden(true)
                Text("**\(recovery.headline)** \(recovery.detail)")
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                GlassEffectContainer(spacing: 6) {
                    HStack(spacing: 6) {
                        ForEach(recovery.buttons, id: \.step) { button in
                            Button(role: button.danger ? .destructive : nil) {
                                context.act.send(.history(.askResume(step: button.step)))
                            } label: {
                                ActionLabel(text: button.label, danger: button.danger && button.enabled)
                            }
                            .buttonStyle(.glass)
                            .tint(button.primary ? .accentColor : nil)
                            .disabled(!button.enabled)
                            .help(button.title)
                            .accessibilityIdentifier(Self.surface(of: button.step))
                        }
                    }
                }
            }
            .controlSize(.small)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(Color.orange.opacity(0.12))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("history.recovery.banner")
        }
    }

    /// Of the opening this sheet was drawn from; another repository's is not shown here.
    private var stopped: Recovery? {
        guard let history = context.cache.history, history.opening == context.details.number else { return nil }
        return history.recovery
    }

    private static func surface(of step: ResumeStep) -> String {
        switch step {
        case .continue: "history.recovery.continue"
        case .skip: "history.recovery.skip"
        case .abort: "history.recovery.abort"
        }
    }
}
