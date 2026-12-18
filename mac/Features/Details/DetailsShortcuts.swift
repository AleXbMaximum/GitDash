import GitDashBinding
import SwiftUI

/// The sheet's chords, bound to buttons that draw nothing: Accel+J puts the dock away or brings
/// it back, Accel+[ and Accel+] step through the list, Accel+1..2 pick the right tab and
/// Alt+Accel+1..3 the left one. The digits follow the order of the frame's choices, as the
/// numbers in their help text do.
struct DetailsShortcuts: View {
    let context: DetailsContext

    var body: some View {
        let details = context.details
        Group {
            Button("Dock") { context.send(.toggleDock) }
                .keyboardShortcut("j", modifiers: .command)
                .accessibilityIdentifier("shell.command.toggle-dock")
            Button("Previous") { step(details.previous) }
                .keyboardShortcut("[", modifiers: .command)
                .accessibilityIdentifier("shell.command.step-repository")
            Button("Next") { step(details.next) }
                .keyboardShortcut("]", modifiers: .command)
            ForEach(Array(details.frame.tabs.enumerated()), id: \.offset) { index, choice in
                Button(choice.title) { context.send(.showTab(tab: choice.id)) }
                    .keyboardShortcut(Self.digit(index), modifiers: .command)
                    .accessibilityIdentifier("shell.command.detail-view-tab")
            }
            ForEach(Array(details.frame.sources.enumerated()), id: \.offset) { index, choice in
                Button(choice.title) { context.send(.showSource(source: choice.id)) }
                    .keyboardShortcut(Self.digit(index), modifiers: [.command, .option])
            }
        }
        .opacity(0)
        .frame(width: 0, height: 0)
        .accessibilityHidden(true)
    }

    private func step(_ step: Step) {
        guard let path = step.path, !DetailsKeyboard.typing else { return }
        context.leave(to: path)
    }

    private static func digit(_ index: Int) -> KeyEquivalent {
        KeyEquivalent(Character(String(index + 1)))
    }
}
