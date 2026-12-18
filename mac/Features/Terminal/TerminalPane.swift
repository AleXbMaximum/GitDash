import GitDashBinding
import SwiftUI

/// The shell, or a provider's own CLI the user chose to run here, in this repository. Its title,
/// its scope and the words for an ended session are the client's.
struct TerminalPane: View {
    let terminal: GitDashBinding.TerminalView
    let context: DetailsContext

    @State private var handle: TerminalHandle?
    @State private var failed = false
    @State private var exited = false

    var body: some View {
        let wording = terminal.wording
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(exited ? wording.exitedTitle : wording.title)
                    .fontWeight(.medium)
                    .accessibilityIdentifier("terminal.title")
                Text(wording.suffix)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .accessibilityIdentifier("terminal.scope")
                Spacer(minLength: 8)
                if failed {
                    Button("Retry") {
                        context.actions.send(.terminal(.retryTerminal(path: terminal.path, mount: terminal.mount)))
                    }
                    .accessibilityIdentifier("terminal.retry")
                    if terminal.canReconnect {
                        Button("Reconnect") {
                            context.actions.send(.terminal(.reconnectTerminal(path: terminal.path, mount: terminal.mount)))
                        }
                        .accessibilityIdentifier("terminal.reconnect")
                    }
                }
                Button("End session") {
                    guard let handle else { return }
                    context.actions.send(.terminal(.endTerminalSession(handle: handle, mount: terminal.mount)))
                }
                .disabled(handle == nil)
                .buttonStyle(.link)
                .help(wording.endTitle)
                .accessibilityIdentifier("terminal.end-session")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            Divider()
            TerminalSurface(
                connection: context.actions.connection,
                path: terminal.path,
                mount: terminal.mount,
                nativeCli: terminal.nativeCli,
                exitedLine: wording.exitedLine,
                onOpen: { opened in
                    handle = opened
                    failed = opened == nil
                    #if DEVELOPMENT_FOLDERS
                    ScriptedSession.attached = opened.map { ($0, terminal.mount) }
                    #endif
                },
                onExit: { exited = true }
            )
            #if DEVELOPMENT_FOLDERS
            .onDisappear {
                if ScriptedSession.attached?.handle == handle { ScriptedSession.attached = nil }
            }
            #endif
            .overlay(alignment: .topLeading) {
                // The line is written into the terminal; this says it to VoiceOver too.
                if exited {
                    Text(wording.exitedLine)
                        .font(.caption)
                        .opacity(0)
                        .frame(width: 1, height: 1)
                        .accessibilityIdentifier("terminal.exited-note")
                }
            }
        }
        .accessibilityElement(children: .contain)
        .onChange(of: exited) { _, now in
            if now { AccessibilityNotification.Announcement(wording.exitedLine).post() }
        }
    }
}
