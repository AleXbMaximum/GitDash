import GitDashBinding
import SwiftUI

/// The prompt field with its Send and Stop. A line break is a plain Return; the chord sends, so a
/// message can have paragraphs, and a turn is refused while another streams, so the draft waits.
struct AgentComposer: View {
    let pane: AgentPane
    let context: DetailsContext

    var body: some View {
        let drafts = AgentDrafts.shared
        let draft = drafts.draft(pane.path)
        let empty = draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        HStack(alignment: .bottom, spacing: 8) {
            ComposerTextView(
                text: Binding(
                    get: { drafts.draft(pane.path) },
                    set: { drafts.setDraft(pane.path, $0) }
                ),
                streaming: pane.streaming,
                label: pane.composer.label,
                onStop: stop
            )
            .frame(minHeight: 22)
            .overlay(alignment: .topLeading) {
                if draft.isEmpty {
                    Text(pane.composer.placeholder)
                        .foregroundStyle(.tertiary)
                        .padding(.top, 4)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            if pane.streaming {
                ProgressView().controlSize(.small)
                Button("Stop", action: stop)
                    .buttonStyle(.glass)
                    .help(pane.composer.stopTitle)
                    .accessibilityIdentifier("agent.stop")
            } else {
                Button("Send") { send(draft) }
                    .buttonStyle(.glassProminent)
                    .disabled(empty)
                    .help(pane.composer.sendTitle)
                    .accessibilityIdentifier("agent.send")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background {
            // The chord works only while the field has something to send and no turn runs.
            Button("Send") { send(draft) }
                .keyboardShortcut(.return, modifiers: .command)
                .disabled(empty || pane.streaming)
                .opacity(0)
                .frame(width: 0, height: 0)
                .accessibilityHidden(true)
                .accessibilityIdentifier("shell.command.agent-send")
        }
    }

    private func send(_ draft: String) {
        guard !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !pane.streaming else { return }
        context.actions.send(.agentChat(.sendAgent(path: pane.path, prompt: draft)))
        AgentDrafts.shared.setDraft(pane.path, "")
    }

    private func stop() {
        context.actions.send(.agentChat(.stopAgent(path: pane.path)))
    }
}
